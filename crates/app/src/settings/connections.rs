//! The connections: who runs the models, and with which key.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use rune::{Beat, Color, Cursor, El, LoopSpec, Sequence, Shadow, TextEdit, TextStyle, Tx, col, el, oklcha, row, text};
use wackchatter_engine::models::{Brand, Source};
use wackchatter_engine::{Change, Command};
use wackchatter_library::{Connection, Job, Key, Kind};
use wackchatter_story::random::Random;

use super::adding::{self, Adding};
use super::{hint, lede};
use crate::app::App;
use crate::brands::logo;
use crate::controls::{FIELD, QUICK, field, labelled, off, plain, segments, solid};
use crate::icons::{self, icon};
use crate::island::{armed, count, ring};
use crate::margin::Tool;
use crate::theme::{Theme, body, mono};

#[derive(Default)]
pub struct Connections {
    /// The one that is open to be changed.
    open: Option<Editor>,
    /// Those that were asked something here, so that what they answered is worth a line.
    asked: HashSet<String>,
    /// The one that was just made. What comes next is to pick a model on it.
    fresh: Option<String>,
    /// A new one on its way.
    pub adding: Option<Adding>,
}

/// A connection as somebody is changing it. Whatever is in its fields is written down when they are
/// left: half an address is a server nobody meant.
struct Editor {
    id: String,
    kind: Kind,
    name: TextEdit,
    address: TextEdit,
    /// Another key, while somebody types or pastes one.
    key: TextEdit,
    headers: Vec<Header>,
    /// What another press does for good.
    armed: Option<Armed>,
}

struct Header {
    number: usize,
    name: TextEdit,
    value: TextEdit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    Clear,
    Delete,
}

const NAME: &str = "connection name";
const ADDRESS: &str = "connection address";
const KEY: &str = "connection key";

impl Editor {
    fn new(connection: &Connection) -> Self {
        let headers = connection.headers.iter().enumerate();
        Self {
            id: connection.id.clone(),
            kind: connection.kind,
            name: TextEdit::new(&*connection.name),
            address: TextEdit::new(&*connection.address),
            key: TextEdit::default(),
            headers: headers
                .map(|(number, (name, value))| Header {
                    number,
                    name: TextEdit::new(&**name),
                    value: TextEdit::new(&**value),
                })
                .collect(),
            armed: None,
        }
    }

    /// The connection with what is written here. Without a name it is called after what it is, and
    /// without an address it stays where it was.
    fn over(&self, old: &Connection) -> Connection {
        let or = |written: &TextEdit, else_: &str| {
            let written = written.text.trim();
            if written.is_empty() { else_.to_owned() } else { written.to_owned() }
        };
        let headers = self.headers.iter().filter(|header| !header.name.text.trim().is_empty());
        Connection {
            kind: self.kind,
            name: or(&self.name, self.kind.name()),
            address: or(&self.address, &old.address),
            headers: headers.map(|one| (one.name.text.trim().to_owned(), one.value.text.trim().to_owned())).collect(),
            ..old.clone()
        }
    }

    fn header(&mut self, number: usize) -> Option<&mut Header> {
        self.headers.iter_mut().find(|header| header.number == number)
    }
}

impl App {
    /// Opens the settings where a new connection is made.
    pub fn add_connection(&mut self, tx: &mut Tx) {
        self.popup = None;
        if self.margin.tool != Some(Tool::Settings) {
            self.open_tool(Some(Tool::Settings));
        }
        self.keep_connection();
        self.settings.connections.open = None;
        self.begin_adding(tx);
    }

    /// Opens the settings on a connection.
    pub fn show_connection(&mut self, id: &str, tx: &mut Tx) {
        if self.margin.tool != Some(Tool::Settings) {
            self.open_tool(Some(Tool::Settings));
        }
        if self.settings.connections.open.as_ref().is_none_or(|editor| editor.id != id) {
            self.turn_connection(id);
        }
        tx.scroll_into_view_in("margin", format!("connection {id}"));
    }

    fn change_connection(&self, id: &str, change: Change) {
        self.send(Command::Connection { id: id.to_owned(), change });
    }

    /// Makes a connection, and asks it at once what it has.
    pub fn make_connection(&mut self, connection: Connection, key: &str) {
        let id = Random::new().uuid();
        self.change_connection(&id, Change::Put(connection));
        if let Some(key) = Key::new(key.trim()) {
            self.change_connection(&id, Change::Key(Some(key)));
        }
        let state = &mut self.settings.connections;
        (state.adding, state.fresh) = (None, Some(id.clone()));
        self.test_connection(&id);
    }

    fn test_connection(&mut self, id: &str) {
        self.settings.connections.asked.insert(id.to_owned());
        self.change_connection(id, Change::Test);
    }

    /// Opens a connection to be changed, or closes it.
    pub fn turn_connection(&mut self, id: &str) {
        self.keep_connection();
        let open = self.settings.connections.open.take().filter(|editor| editor.id == id).is_some();
        let source = self.view.market.source(id).filter(|_| !open);
        self.settings.connections.open = source.map(|source| Editor::new(&source.connection));
    }

    /// Writes down what is in the fields of the one that is open.
    pub fn keep_connection(&mut self) {
        let Some(editor) = &mut self.settings.connections.open else { return };
        let Some(source) = self.view.market.source(&editor.id) else { return };
        let (id, new) = (editor.id.clone(), editor.over(&source.connection));
        let key = Key::new(editor.key.text.trim());
        editor.key = TextEdit::default();
        if new != source.connection {
            // What the last server said says nothing about another one.
            if !new.same_server(&source.connection) {
                self.settings.connections.asked.remove(&id);
            }
            self.change_connection(&id, Change::Put(new));
        }
        if key.is_some() {
            self.change_connection(&id, Change::Key(key));
            self.test_connection(&id);
        }
    }

    /// Does something for good the second time somebody asks for it.
    fn sure(&mut self, what: Armed) -> Option<String> {
        let editor = self.settings.connections.open.as_mut()?;
        let sure = editor.armed == Some(what);
        editor.armed = (!sure).then_some(what);
        sure.then(|| editor.id.clone())
    }

    /// Takes in what became of the connections.
    pub fn tend_connections(&mut self) {
        let (market, state) = (&self.view.market, &mut self.settings.connections);
        if state.open.as_ref().is_some_and(|editor| market.source(&editor.id).is_none()) {
            state.open = None;
        }
        // One that was just made and doesn't answer is there to be put right.
        let failed = state.fresh.as_ref().and_then(|id| market.source(id)).filter(|source| source.failed.is_some());
        if let Some(source) = failed.filter(|_| state.open.is_none()) {
            state.open = Some(Editor::new(&source.connection));
            state.fresh = None;
        }
    }
}

pub fn view(app: &App) -> El {
    let theme = &app.look.theme;
    let state = &app.settings.connections;
    let sources = &app.view.market.connections;
    let cards = sources.iter().map(|source| card(app, source));
    let new = match &state.adding {
        Some(adding) => adding::view(app, adding),
        None => row()
            .key("new connection")
            .w_full()
            .h(42.0)
            .center()
            .gap(8.0)
            .radius(14.0)
            .border(1.0, theme.line_strong)
            .border_dash(4.0, 3.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("New connection")
            .on_press(|app: &mut App, tx: &mut Tx| app.add_connection(tx))
            .child(icon(&icons::PLUS, icons::SMALL, theme.muted).group_color(theme.text))
            .child(text("New connection").font(body(13.0, 400.0)).color(theme.muted).group_color(theme.text)),
    };
    let none = (sources.is_empty() && state.adding.is_none())
        .then(|| hint("No connections yet. Add one, then pick a model in the island.", theme));
    col()
        .w_full()
        .gap(20.0)
        .child(lede("Set once. Models are picked where they’re used.", theme))
        .child(col().w_full().gap(8.0).children(cards).child(new).children(none))
}

/// The box everything about one connection is in.
pub fn boxed(open: bool, theme: &Theme) -> El {
    let line = if open { theme.accent_line } else { theme.line };
    col().w_full().radius(16.0).fill(theme.under(if open { 0.12 } else { 0.08 })).border(1.0, line)
}

/// Whose server it is: their logo, or their initials.
pub fn mark(brand: Option<Brand>, name: &str, kind: Kind, theme: &Theme) -> El {
    let hue = theme.character.hue;
    let [back, ink] = if kind == Kind::OpenRouter {
        [oklcha(0.32, 0.06, 270.0, 1.0), oklcha(0.9, 0.06, 270.0, 1.0)]
    } else {
        [oklcha(0.3, 0.03, hue, 1.0), theme.soft]
    };
    let sign = match brand {
        Some(_) => logo(brand, 20.0, theme),
        None => text(initials(name)).font(mono(12.0)).color(ink).nowrap(),
    };
    el().w(38.0).h(38.0).center().radius(11.0).fill(back).child(sign)
}

/// "OR" for OpenRouter, and "LM" for LM Studio.
fn initials(name: &str) -> String {
    let large: String = name.chars().filter(|letter| letter.is_uppercase()).take(2).collect();
    if !large.is_empty() {
        return large;
    }
    let first = name.trim().chars().next();
    first.map_or_else(|| "{ }".into(), |letter| letter.to_uppercase().collect())
}

/// A server without what every address begins with.
pub fn short(address: &str) -> &str {
    let address = address.split_once("://").map_or(address, |(_, rest)| rest);
    address.trim_end_matches('/')
}

fn health(source: &Source, still: bool, theme: &Theme) -> El {
    const PULSE: &[Beat] = &[Beat::new(0.0).opacity(0.5).scale(0.55), Beat::new(2.4).opacity(0.0).scale(1.4)];
    let around = oklcha(0.14, 0.02, theme.character.hue, 1.0);
    let (color, help) = if source.failed.is_some() {
        (theme.danger, "It didn’t answer the last time")
    } else if source.needs_key {
        (oklcha(0.84, 0.1, 70.0, 1.0), "No key saved, and this provider needs one")
    } else {
        (theme.lore, "Ready")
    };
    let well = source.failed.is_none() && !source.needs_key;
    el().w(11.0)
        .h(11.0)
        .radius(5.5)
        .fill(color)
        .box_shadow(Shadow { spread: 2.5, color: around, ..Shadow::default() })
        .help(help)
        .children(well.then(|| ring(11.0, 4.0, theme.lore, PULSE, still)))
}

/// What a connection's models are picked for.
fn serves(source: &Source, theme: &Theme) -> El {
    let chip = |words: &'static str, ink: Color, back: Color| {
        let font = TextStyle { line_height: 15.75, ..body(10.5, 400.0) };
        el().px(7.0).py(1.0).radius(6.0).fill(back).child(text(words).font(font).color(ink).nowrap())
    };
    let jobs = source.jobs.iter().map(|job| match job {
        Job::Chat => "chat",
        Job::Summary => "summary",
        Job::Nexus => "memory",
        Job::Cocreator => "co-creator",
        Job::SideChat => "side chat",
    });
    let mut chips: Vec<El> = jobs.map(|job| chip(job, theme.accent, theme.accent_soft)).collect();
    if chips.is_empty() {
        chips.push(chip("not used yet", theme.faint, theme.raised));
    }
    row().flex_wrap().gap(4.0).mt(3.0).children(chips)
}

fn card(app: &App, source: &Arc<Source>) -> El {
    let theme = &app.look.theme;
    let state = &app.settings.connections;
    let Connection { id, name, kind, address, .. } = &source.connection;
    let editor = state.open.as_ref().filter(|editor| editor.id == *id);
    let turned = id.clone();
    let place = format!("{}{}", short(address), if source.needs_key { " · no key" } else { "" });
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .cursor(Cursor::Pointer)
        .label(name.clone())
        .expanded(editor.is_some())
        .on_press(move |app: &mut App, _: &mut Tx| app.turn_connection(&turned))
        .child(text(name.as_str()).font(body(14.0, 600.0)).color(theme.text).truncate())
        .child(text(place).font(mono(10.5)).color(theme.faint).truncate())
        .child(serves(source, theme));
    let health = health(source, app.still.get(), theme).pin(None, None, Some(-2.0), Some(-2.0));
    let head = row()
        .key("head")
        .w_full()
        .items_center()
        .gap(12.0)
        .padding(13.0)
        .child(mark(source.brand, name, *kind, theme).child(health))
        .child(words)
        .child(test(source, app.still.get(), theme));
    boxed(editor.is_some(), theme)
        .key(format!("connection {id}"))
        .child(head)
        .children(answer(source, state, theme))
        .children(editor.map(|editor| fields(source, editor, theme)))
}

/// Asks it what it has.
fn test(source: &Source, still: bool, theme: &Theme) -> El {
    const TURNS: &[Beat] = &[Beat::new(0.0), Beat::new(0.8).rotate(std::f32::consts::TAU)];
    let sign = icon(&icons::BOLT, icons::TINY, theme.soft);
    let sign =
        if source.asking && !still { sign.looping(LoopSpec::sequence(Sequence::new(TURNS).repeating())) } else { sign };
    let label = if source.asking { "Testing…" } else { "Test" };
    let button = row()
        .h(28.0)
        .items_center()
        .gap(6.0)
        .px(12.0)
        .radius(14.0)
        .border(1.0, theme.line_strong)
        .label(format!("{label} {}", source.connection.name))
        .child(sign)
        .child(text(label).font(body(12.0, 400.0)).color(theme.soft).nowrap());
    if source.asking {
        return button.disabled(true).cursor(Cursor::Default);
    }
    let id = source.connection.id.clone();
    button.hover_fill(theme.hover).hover_motion(QUICK, QUICK).cursor(Cursor::Pointer).on_press(
        move |app: &mut App, _: &mut Tx| {
            app.keep_connection();
            app.test_connection(&id);
        },
    )
}

/// What it said when it was asked.
fn answer(source: &Source, state: &Connections, theme: &Theme) -> Option<El> {
    let id = &source.connection.id;
    if source.asking || !state.asked.contains(id) {
        return None;
    }
    let said = |ink: Color, back: Color, words: String| {
        let words = text(words).font(body(12.0, 400.0)).color(ink).wrap().wrap_anywhere().shrink().min_w(0.0);
        row().w_full().px(11.0).py(8.0).radius(10.0).fill(back).child(words)
    };
    let inside = match (&source.failed, source.took) {
        (Some(why), _) => vec![said(theme.danger, theme.danger_soft, why.to_string())],
        (None, Some(took)) => {
            let models = count(source.offers.as_ref().map_or(0, |offers| offers.len()), "model");
            let fresh = state.fresh.as_ref() == Some(id);
            let words =
                if fresh { format!("Works. {models} on offer.") } else { format!("{} · {models} on offer", ms(took)) };
            let from = id.clone();
            let choose = fresh.then(|| {
                let choose = solid("Choose a model", theme.accent, theme.accent_ink);
                row().child(choose.on_press(move |app: &mut App, tx: &mut Tx| {
                    app.settings.connections.fresh = None;
                    app.choose_model_on(Job::Chat, &from, tx);
                }))
            });
            std::iter::once(said(theme.lore, theme.lore_soft, words)).chain(choose).collect()
        }
        (None, None) => return None,
    };
    Some(col().key("answer").w_full().gap(10.0).mt(-4.0).pl(62.0).pr(13.0).pb(13.0).role("status").children(inside))
}

fn ms(took: Duration) -> String {
    format!("{} ms answered", took.as_millis())
}

fn fields(source: &Source, editor: &Editor, theme: &Theme) -> El {
    let leaves = |field: El| {
        field.single_line().on_focus_change(|app: &mut App, on, _: &mut Tx| {
            if !on {
                app.keep_connection();
            }
        })
    };
    let done = |field: El| field.on_submit(|app: &mut App, _: &mut Tx| app.keep_connection());
    let name = leaves(field(&editor.name, NAME, FIELD, "", theme))
        .label_static("Name")
        .on_edit_opt(|app: &mut App| app.settings.connections.open.as_mut().map(|editor| &mut editor.name));
    let address = leaves(field(&editor.address, ADDRESS, FIELD, editor.kind.address(), theme))
        .label_static("Endpoint")
        .spellcheck(false)
        .on_edit_opt(|app: &mut App| app.settings.connections.open.as_mut().map(|editor| &mut editor.address));
    let kinds = Kind::ALL.map(|kind| (kind.name(), kind == editor.kind, false));
    let kinds = segments("Provider", kinds, theme, |app, n, _| {
        let Some(editor) = &mut app.settings.connections.open else { return };
        if editor.kind != Kind::ALL[n] {
            // An address of one means nothing to another.
            editor.kind = Kind::ALL[n];
            editor.address = TextEdit::new(editor.kind.address());
            app.keep_connection();
        }
    });

    let stored = match source.key.as_deref() {
        Some("") => "Stored".to_owned(),
        Some(ending) => format!("Stored — ends {ending}"),
        None => "Not set".to_owned(),
    };
    let written = !editor.key.text.is_empty();
    let sure = editor.armed == Some(Armed::Clear);
    let keep = plain(
        None,
        if written {
            "Save"
        } else if sure {
            "Clear it?"
        } else {
            "Clear"
        },
        theme,
    );
    let keep = if written {
        keep.on_press(|app: &mut App, _: &mut Tx| app.keep_connection())
    } else if source.key.is_some() {
        disarms(keep).on_press(|app: &mut App, _: &mut Tx| {
            if let Some(id) = app.sure(Armed::Clear) {
                app.change_connection(&id, Change::Key(None));
            }
        })
    } else {
        off(keep)
    };
    let key = leaves(field(&editor.key, KEY, FIELD, "", theme))
        .label_static("API key")
        .secure()
        .placeholder(stored, theme.faint)
        .on_edit_opt(|app: &mut App| app.settings.connections.open.as_mut().map(|editor| &mut editor.key));
    let key = row().w_full().items_center().gap(8.0).child(done(key).grow(1.0)).child(keep);
    let local = if source.here { " A server on this Mac usually needs none." } else { "" };
    let about_key = format!("Kept in a file only you can read, and sent to nobody but this endpoint.{local}");

    let headers = editor.headers.iter().map(|header| {
        let number = header.number;
        let name = leaves(field(&header.name, format!("header name {number}"), FIELD, "Header name", theme))
            .label_static("Header name")
            .spellcheck(false)
            .on_edit_opt(move |app: &mut App| {
                app.settings.connections.open.as_mut()?.header(number).map(|header| &mut header.name)
            });
        let value = leaves(field(&header.value, format!("header value {number}"), FIELD, "Value", theme))
            .label_static("Header value")
            .spellcheck(false)
            .on_edit_opt(move |app: &mut App| {
                app.settings.connections.open.as_mut()?.header(number).map(|header| &mut header.value)
            });
        let remove = el()
            .w(30.0)
            .h(30.0)
            .center()
            .radius(15.0)
            .hover_group()
            .hover_fill(theme.hover)
            .hover_motion(QUICK, QUICK)
            .cursor(Cursor::Pointer)
            .label_static("Remove header")
            .help("Remove header")
            .on_press(move |app: &mut App, _: &mut Tx| {
                if let Some(editor) = &mut app.settings.connections.open {
                    editor.headers.retain(|header| header.number != number);
                }
                app.keep_connection();
            })
            .child(icon(&icons::TRASH, icons::SMALL, theme.faint).group_color(theme.text));
        row()
            .key(format!("header {number}"))
            .w_full()
            .items_center()
            .gap(8.0)
            .child(name.grow(1.0))
            .child(value.grow(1.5))
            .child(remove)
    });
    let add = plain(Some(&icons::PLUS), "Add header", theme).on_press(|app: &mut App, tx: &mut Tx| {
        let Some(editor) = &mut app.settings.connections.open else { return };
        let number = editor.headers.iter().map(|header| header.number + 1).max().unwrap_or(0);
        editor.headers.push(Header { number, name: TextEdit::default(), value: TextEdit::default() });
        tx.focus_when_shown(format!("header name {number}"), false);
    });
    let headers = col().w_full().gap(8.0).children(headers).child(row().child(add));

    let sure = editor.armed == Some(Armed::Delete);
    let delete = plain(Some(&icons::TRASH), if sure { "Click again to delete" } else { "Delete" }, theme);
    let delete = if sure { armed(delete, theme) } else { delete };
    let delete = disarms(delete).on_press(|app: &mut App, _: &mut Tx| {
        if let Some(id) = app.sure(Armed::Delete) {
            app.settings.connections.open = None;
            app.change_connection(&id, Change::Remove);
        }
    });
    let wide = |label, control: El, about: Option<El>| {
        col().w_full().child(labelled(label, control, None, theme)).children(about)
    };
    let small = |words: String| text(words).font(body(11.0, 400.0)).color(theme.faint).wrap().mt(4.0);
    let about_address = "The base URL, without /chat/completions. Changing it clears the stored key, which belongs to \
                         the old one.";
    let about_headers = "Sent with every request, after ours — yours win. {{key}} in a value sends the stored API \
                         key; an empty value removes a header (e.g. authorization).";
    col()
        .key("fields")
        .w_full()
        .gap(16.0)
        .pt(3.0)
        .px(15.0)
        .pb(15.0)
        .child(wide("Name", done(name), None))
        .child(wide("Provider", kinds, None))
        .child(wide("Endpoint", done(address), Some(small(about_address.into()))))
        .child(wide("API key", key, Some(small(about_key))))
        .child(wide("Custom headers", headers, Some(small(about_headers.into()))))
        .child(row().child(delete))
}

/// Whoever goes elsewhere has thought better of it.
fn disarms(button: El) -> El {
    button.on_focus_change(|app: &mut App, on, _: &mut Tx| {
        if let Some(editor) = app.settings.connections.open.as_mut().filter(|_| !on) {
            editor.armed = None;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_without_a_logo_has_its_initials() {
        let all = ["OpenRouter", "LM Studio", "Ollama", "Ollama Cloud", "llama.cpp", "", " my own"].map(initials);
        assert_eq!(all, ["OR", "LM", "O", "OC", "L", "{ }", "M"]);
        assert_eq!(short("https://api.deepseek.com/"), "api.deepseek.com");
        assert_eq!(short("localhost:11434/v1"), "localhost:11434/v1");
    }

    #[test]
    fn whatever_is_left_empty_stays_as_it_was() {
        let old = Connection {
            id: "a".into(),
            name: "Mine".into(),
            address: "http://localhost:1234/v1".into(),
            headers: vec![("X-One".into(), "1".into())],
            shows_thinking: true,
            ..Connection::default()
        };
        let mut editor = Editor::new(&old);
        assert_eq!(editor.over(&old), old);
        editor.name = TextEdit::new("  ");
        editor.address = TextEdit::new("");
        editor.headers.push(Header { number: 1, name: TextEdit::new(" "), value: TextEdit::new("lost") });
        assert_eq!(editor.over(&old), Connection { name: "OpenAI-compatible".into(), ..old });
    }
}
