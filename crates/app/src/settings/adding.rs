//! A new connection: pick who runs the models, and the only thing left to say is the key.

use std::borrow::Cow;
use std::sync::Arc;

use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text};
use wackchatter_engine::models::{Market, Running, Server, Vendor, kind_at};
use wackchatter_engine::{Choose, Command};
use wackchatter_library::{Connection, Job, Kind};

use super::connections::{boxed, mark, short};
use super::{heading, hint};
use crate::app::App;
use crate::controls::{FIELD, QUICK, field, labelled, off, plain, scrolls, solid};
use crate::icons::{self, icon};
use crate::island::count;
use crate::popup::Pane;
use crate::theme::{Theme, body};

/// Who most people have a key of.
const OFTEN: [&str; 4] = ["openrouter", "anthropic", "openai", "deepseek"];
/// The servers that are listed whether they run or not.
const LISTED: usize = 2;

const SEARCH: &str = "providers";
const ADDRESS: &str = "new address";
const KEY: &str = "new key";
/// How tall one of a long list is, and how long that gets.
const ROW: f32 = 50.0;
const TALLEST: f32 = 320.0;

pub enum Adding {
    /// Somebody looks for whoever runs the models.
    Who(Box<TextEdit>),
    /// They found them, or have an address of their own.
    Key(Box<Found>),
}

/// Whoever is about to be connected to.
pub struct Found {
    /// Nobody anyone has heard of, when somebody wrote the address themselves.
    vendor: Option<Vendor>,
    address: TextEdit,
    key: TextEdit,
}

impl Adding {
    fn at(vendor: Option<Vendor>, address: &str) -> Self {
        Self::Key(Box::new(Found { vendor, address: TextEdit::new(address), key: TextEdit::default() }))
    }

    fn field(&mut self, which: &str) -> Option<&mut TextEdit> {
        match (self, which) {
            (Self::Who(edit), SEARCH) => Some(edit),
            (Self::Key(found), ADDRESS) => Some(&mut found.address),
            (Self::Key(found), KEY) => Some(&mut found.key),
            _ => None,
        }
    }
}

impl App {
    pub fn begin_adding(&mut self, tx: &mut Tx) {
        self.settings.connections.adding = Some(Adding::Who(Box::default()));
        self.send(Command::Models(Choose::LookAround));
        // It is under all the others, and a long list of its own.
        tx.scroll_key_to("adding", 8.0);
        tx.focus_when_shown(SEARCH, false);
    }

    fn add_from(&mut self, vendor: Option<Vendor>, address: &str, tx: &mut Tx) {
        let asks = if vendor.is_some() { KEY } else { ADDRESS };
        self.settings.connections.adding = Some(Adding::at(vendor, address));
        tx.focus_when_shown(asks, false);
    }

    /// Connects to a server on this computer, which wants no key.
    fn add_near(&mut self, server: &Server, tx: &mut Tx) {
        if matches!(server.running, Running::Yes(_)) {
            let (name, address) = (server.name.to_string(), server.address.to_string());
            self.make_connection(made(name, Kind::Compatible, address), "");
        } else {
            // It may only be somewhere else than usual.
            self.add_from(None, &server.address, tx);
        }
    }

    /// Connects to one of those, and asks which of its models whoever comes should speak through.
    pub fn speak_through(&mut self, server: &Server, tx: &mut Tx) {
        let (name, address) = (server.name.to_string(), server.address.to_string());
        self.make_connection(made(name, Kind::Compatible, address), "");
        self.open_island(Pane::Model(Job::Chat), tx);
    }

    fn connect(&mut self) {
        let Some(Adding::Key(found)) = &self.settings.connections.adding else { return };
        let Found { vendor, address, key } = &**found;
        let key = key.text.clone();
        let connection = match vendor {
            Some(vendor) => made(vendor.name.to_string(), vendor.kind, vendor.address.to_string()),
            None => {
                let address = address.text.trim();
                if address.is_empty() {
                    return;
                }
                // People paste them from anywhere, and a browser shows them without this.
                let address = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
                let host = short(&address).split(['/', ':']).next().unwrap_or_default().to_owned();
                made(host, kind_at(&address), address)
            }
        };
        self.make_connection(connection, &key);
    }

    fn stop_adding(&mut self) {
        self.settings.connections.adding = None;
    }
}

fn made(name: String, kind: Kind, address: String) -> Connection {
    Connection { name, kind, address, shows_thinking: true, ..Connection::default() }
}

/// Whoever is called something like this, those that begin with it first.
fn found(market: &Market, typed: &str) -> Vec<Vendor> {
    let typed = typed.trim().to_lowercase();
    let rank = |vendor: &Vendor| {
        let name = vendor.name.to_lowercase();
        if name.starts_with(&typed) {
            Some(0)
        } else if name.contains(&typed) {
            Some(1)
        } else {
            (vendor.id.contains(&*typed) || vendor.address.contains(&*typed)).then_some(2)
        }
    };
    let mut found: Vec<(u8, &Vendor)> =
        market.vendors.iter().filter_map(|vendor| Some((rank(vendor)?, vendor))).collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, vendor)| vendor.clone()).collect()
}

pub fn view(app: &App, adding: &Adding) -> El {
    let theme = &app.look.theme;
    let close = el()
        .w(28.0)
        .h(28.0)
        .center()
        .radius(14.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Cancel")
        .on_press(|app: &mut App, _: &mut Tx| app.stop_adding())
        .child(icon(&icons::CLOSE, icons::TINY, theme.faint).group_color(theme.text));
    let title = text("New connection").font(body(14.0, 600.0)).color(theme.text);
    let head = row().w_full().items_center().justify_between().child(title).child(close);
    let inside = match adding {
        Adding::Who(typed) => who(app, typed),
        Adding::Key(found) => how(found, theme),
    };
    boxed(true, theme)
        .key("adding")
        .padding(13.0)
        .gap(12.0)
        .on_escape(|app: &mut App, _: &mut Tx| app.stop_adding())
        .child(head)
        .children(inside)
}

fn typed(edit: &TextEdit, which: &'static str, label: &'static str, hint: &'static str, theme: &Theme) -> El {
    field(edit, which, FIELD, hint, theme)
        .single_line()
        .spellcheck(false)
        .label_static(label)
        .on_edit_opt(move |app: &mut App| app.settings.connections.adding.as_mut()?.field(which))
}

/// Everybody there is to connect to.
fn who(app: &App, search: &TextEdit) -> Vec<El> {
    let theme = &app.look.theme;
    let market = &app.view.market;
    let many = format!("Search {} providers", market.vendors.len());
    let field = typed(search, SEARCH, "Search providers", "", theme).placeholder(many, theme.faint).on_input_key(
        |app: &mut App, event: &KeyEvent, tx: &mut Tx| {
            let Some(Adding::Who(typed)) = &app.settings.connections.adding else { return false };
            let first = found(&app.view.market, &typed.text).into_iter().next();
            let go = event.key == Key::Enter && !typed.text.trim().is_empty();
            if let Some(vendor) = first.filter(|_| go) {
                let address = vendor.address.clone();
                app.add_from(Some(vendor), &address, tx);
            }
            go
        },
    );
    let elsewhere = option(
        el().w(38.0).center().child(icon(&icons::PLUS, icons::MEDIUM, theme.muted)),
        "Another address",
        "A server of your own, or one that isn’t listed",
        None,
        theme,
    )
    .key("another address")
    .on_press(|app: &mut App, tx: &mut Tx| app.add_from(None, "", tx));
    if !search.text.trim().is_empty() {
        let found: Arc<[Vendor]> = found(market, &search.text).into();
        let nothing = found.is_empty().then(|| hint(format!("Nobody here is called “{}”.", search.text.trim()), theme));
        return std::iter::once(field)
            .chain(nothing)
            .chain((!found.is_empty()).then(|| list(found, theme)))
            .chain([elsewhere])
            .collect();
    }
    let often = OFTEN.iter().filter_map(|id| market.vendors.iter().find(|vendor| *vendor.id == **id));
    let often = often.map(|one| vendor(one, theme));
    let near = market.nearby.iter().enumerate();
    let near = near.filter(|(at, server)| *at < LISTED || matches!(server.running, Running::Yes(_)));
    let near: Vec<El> = near.map(|(_, one)| server(one, theme)).collect();
    let near = (!near.is_empty())
        .then(|| col().w_full().gap(2.0).child(heading("On this Mac", theme).px(8.0).pb(4.0)).children(near));
    let often = col().w_full().gap(2.0).child(heading("Often used", theme).px(8.0).pb(4.0)).children(often);
    std::iter::once(field).chain([often]).chain(near).chain([elsewhere]).collect()
}

fn option(sign: El, name: &str, about: &str, end: Option<El>, theme: &Theme) -> El {
    let about = text(about.to_owned()).font(TextStyle { line_height: 15.0, ..body(11.5, 400.0) });
    row()
        .w_full()
        .h(ROW)
        .items_center()
        .gap(12.0)
        .px(8.0)
        .radius(12.0)
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label(name.to_owned())
        .child(sign)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(name.to_owned()).font(body(13.5, 500.0)).color(theme.text).truncate())
                .child(about.color(theme.muted).truncate()),
        )
        .children(end)
}

fn vendor(vendor: &Vendor, theme: &Theme) -> El {
    let sign = mark(vendor.brand, &vendor.name, vendor.kind, theme);
    let about = count(vendor.models, "model");
    let picked = vendor.clone();
    option(sign, &vendor.name, &about, None, theme)
        .key(format!("vendor {}", vendor.id))
        .on_press(move |app: &mut App, tx: &mut Tx| app.add_from(Some(picked.clone()), &picked.address, tx))
}

fn server(server: &Server, theme: &Theme) -> El {
    let (about, here) = match server.running {
        Running::Asking => ("Looking for it…".to_owned(), false),
        Running::No => ("Not running".to_owned(), false),
        Running::Yes(0) => ("Running, without a model yet".to_owned(), true),
        Running::Yes(models) => (format!("Running, {}", count(models, "model")), true),
    };
    let light = here.then(|| el().w(8.0).h(8.0).mr(6.0).radius(4.0).fill(theme.lore));
    let picked = server.clone();
    option(mark(None, &server.name, Kind::Compatible, theme), &server.name, &about, light, theme)
        .key(format!("server {}", server.name))
        .on_press(move |app: &mut App, tx: &mut Tx| app.add_near(&picked, tx))
}

/// Everybody that was found.
fn list(found: Arc<[Vendor]>, theme: &Theme) -> El {
    let keys = Arc::clone(&found);
    let tall = (found.len() as f32 * ROW).min(TALLEST);
    let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        found.len(),
        ROW,
        move |_: &App, at| Cow::Owned(format!("vendor {}", keys[at].id)),
        move |app: &App, at| vendor(&found[at], &app.look.theme),
    );
    let rows = rows.virtual_row_heights(|_: &App, _| ROW);
    scrolls(col().key("providers found").w_full().h(tall).child(rows), theme)
}

/// Everything it still takes to connect.
fn how(Found { vendor, address, key }: &Found, theme: &Theme) -> Vec<El> {
    let submit = |field: El| field.on_submit(|app: &mut App, _: &mut Tx| app.connect());
    let key = submit(typed(key, KEY, "API key", "Paste your key here", theme)).secure();
    let connect = solid("Connect", theme.accent, theme.accent_ink);
    let ready = vendor.is_some() || !address.text.trim().is_empty();
    let connect = if ready { connect.on_press(|app: &mut App, _: &mut Tx| app.connect()) } else { off(connect) };
    let back = plain(None, "Back", theme).on_press(|app: &mut App, tx: &mut Tx| app.begin_adding(tx));
    let buttons = row().gap(8.0).child(connect).child(back);
    let Some(vendor) = vendor else {
        let address = submit(typed(address, ADDRESS, "Address", "http://localhost:5001/v1", theme));
        let about = "The base URL, without /chat/completions.";
        return vec![
            labelled("Address", address, Some(about), theme),
            labelled("API key", key.placeholder("Most servers of your own need none", theme.faint), None, theme),
            buttons,
        ];
    };
    let font = TextStyle { line_height: 15.75, ..crate::theme::mono(10.5) };
    let name = text(&*vendor.name).font(body(14.0, 600.0)).color(theme.text).truncate();
    let place = text(short(&vendor.address).to_owned()).font(font).color(theme.faint).truncate();
    let who = row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(mark(vendor.brand, &vendor.name, vendor.kind, theme))
        .child(col().grow(1.0).min_w(0.0).child(name).child(place));
    vec![who, key, buttons]
}
