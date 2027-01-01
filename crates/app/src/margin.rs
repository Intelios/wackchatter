//! The margin: a tool set on the page beside the chat, which makes room for it.

use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use crate::app::{App, timers};
use crate::characters;
use crate::controls::QUICK;
use crate::find::Area;
use crate::icons::{self, icon};
use crate::inspect;
use crate::lorebooks;
use crate::memory;
use crate::personas;
use crate::preset;
use crate::reader;
use crate::settings;
use crate::theme::{COLUMN, GLIDE, SETTLE, body, display};
use rune::{Cursor, Curve, Cx, Effect, El, Icon, Live, TextStyle, Transition, Tx, Vec2, col, el, row, text};
use wackchatter_engine::Library;

/// What can stand there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Characters,
    Lorebooks,
    Personas,
    /// The card of whoever the chat is with. It has no button of its own: it is opened from them.
    Card,
    Preset,
    Memory,
    Settings,
    Inspect,
}

/// Which side of the chat a tool stands on: whoever and whatever a chat is made of on the left, and
/// how it is written on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Tool {
    /// In the order the wings have them.
    pub fn all() -> impl Iterator<Item = Self> {
        let left = [Self::Characters, Self::Lorebooks, Self::Personas];
        left.into_iter().chain([Self::Preset, Self::Memory, Self::Settings, Self::Inspect])
    }

    pub const fn side(self) -> Side {
        match self {
            Self::Characters | Self::Lorebooks | Self::Personas => Side::Left,
            Self::Card | Self::Preset | Self::Memory | Self::Settings | Self::Inspect => Side::Right,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Characters => "Characters",
            Self::Lorebooks => "Lorebooks",
            Self::Personas => "Personas",
            Self::Card => "The card",
            Self::Preset => "Preset",
            Self::Memory => "Memory",
            Self::Settings => "Settings",
            Self::Inspect => "Inspect",
        }
    }

    pub const fn sign(self) -> &'static Icon {
        match self {
            Self::Characters => &icons::USERS,
            Self::Lorebooks => &icons::BOOK,
            Self::Personas => &icons::PERSONA,
            Self::Card => &icons::CARD,
            Self::Preset => &icons::SLIDERS,
            Self::Memory => &icons::MEMORY,
            Self::Settings => &icons::GEAR,
            Self::Inspect => &icons::INSPECT,
        }
    }
}

/// How much of the window a tool takes. One with a lot to show takes more, as long as this much is
/// left for the chat.
const NARROW: f32 = 440.0;
const WIDE: f32 = 880.0;
const LEAST: f32 = 140.0;
/// How long the chat and the island take to move over, in seconds.
const MOVES: f32 = 0.6;

pub struct Margin {
    pub tool: Option<Tool>,
    /// The tool shows something that takes more room than it does by itself.
    wide: bool,
    /// The pointer is on it.
    pub pointed: bool,
    /// How far the messages, the composer and the island still are from where they belong.
    pub messages: Live<[f32; 2]>,
    pub line: Live<[f32; 2]>,
    pub island: Live<[f32; 2]>,
    /// How much there is of the line between the chat and the tool.
    line_down: Live<f32>,
    apart: Apart,
}

/// Whether all of this was set apart. It has to be drawn there before it can glide back: of two values that something
/// is given for the same frame, only the last one counts.
enum Apart {
    No,
    Set,
    /// In the frame at this time.
    Drawn(f64),
}

impl Default for Margin {
    fn default() -> Self {
        let there = || Live::new([0.0, 0.0]);
        let line_down = Live::new(1.0);
        Self {
            tool: None,
            wide: false,
            pointed: false,
            messages: there(),
            line: there(),
            island: there(),
            line_down,
            apart: Apart::No,
        }
    }
}

impl Margin {
    /// How much of a window this wide it takes.
    pub fn width(&self, window: f32) -> f32 {
        match self.tool {
            Some(Tool::Inspect) => WIDE.min(window - LEAST),
            Some(_) => (if self.wide { WIDE } else { NARROW }).min(window - LEAST),
            None => 0.0,
        }
    }

    /// Has something be in its new place at once, for as long as it is set apart from there. Rune would let it
    /// slide by itself as well, and it would begin as far on the wrong side.
    pub fn lands(&self, what: El) -> El {
        if matches!(self.apart, Apart::No) { what } else { what.instant_changes() }
    }

    /// Where the rest begins, which is the chat's, and how wide that is.
    pub fn room(&self, window: f32) -> (f32, f32) {
        let width = self.width(window);
        let left = if self.tool.is_some_and(|tool| tool.side() == Side::Left) { width } else { 0.0 };
        (left, window - width)
    }
}

impl App {
    /// Whether there is anything for a tool to show.
    pub fn has(&self, tool: Tool) -> bool {
        match tool {
            Tool::Card => self.view.chat.as_ref().is_some_and(|chat| !chat.reading.sections.is_empty()),
            Tool::Inspect => self.view.chat.is_some(),
            // Somebody who moves the library from there is still there when it has arrived.
            Tool::Settings if matches!(self.view.library, Library::Copying(_) | Library::Opening) => {
                !self.view.safe.root.as_os_str().is_empty()
            }
            _ => matches!(self.view.library, Library::Open(_)),
        }
    }

    /// Opens a tool, or closes it if it is the one that is open.
    pub fn turn_tool(&mut self, tool: Tool, tx: &mut Tx) {
        self.open_tool((self.margin.tool != Some(tool)).then_some(tool), tx);
    }

    pub fn open_tool(&mut self, tool: Option<Tool>, tx: &mut Tx) {
        self.remember_characters(tx);
        self.change_tool(tool);
        if tool == Some(Tool::Characters) {
            self.begin_characters(tx);
        }
    }

    fn change_tool(&mut self, tool: Option<Tool>) {
        self.choosing = None;
        match self.margin.tool {
            Some(Tool::Settings) => self.leave_settings(),
            Some(Tool::Preset) => self.leave_preset(),
            Some(Tool::Characters) => self.leave_characters(),
            Some(Tool::Lorebooks) => self.leave_lorebooks(),
            Some(Tool::Personas) => self.leave_personas(),
            Some(Tool::Card) => self.leave_card(),
            Some(Tool::Memory) => self.leave_memory(),
            _ => {}
        }
        self.make_room(|margin| (margin.tool, margin.wide) = (tool, false));
        self.margin.pointed &= tool.is_some();
        self.margin.line_down.snap(0.0);
        match tool {
            Some(Tool::Preset) => self.begin_preset(),
            Some(Tool::Lorebooks) => self.begin_lorebooks(),
            Some(Tool::Memory) => self.begin_memory(),
            _ => {}
        }
        self.begin_inspect(tool == Some(Tool::Inspect));
    }

    /// Gives the tool that is open more room, or as much as it takes by itself.
    pub fn widen(&mut self, wide: bool) {
        if self.margin.wide != wide {
            self.make_room(|margin| margin.wide = wide);
        }
    }

    /// Changes how much the margin takes, and has the chat and the island move over.
    fn make_room(&mut self, change: impl FnOnce(&mut Margin)) {
        let window = self.window.get();
        let (before, stood) = (self.margin.room(window), self.island.middle(self.stand()));
        change(&mut self.margin);
        let (after, stands) = (self.margin.room(window), self.island.middle(self.stand()));
        if window == 0.0 {
            // Nothing was ever drawn.
            return;
        }
        // Everything is laid out for its new place at once, and only moves there: a chat whose lines broke anew in
        // every frame would be a lot to look at, and a lot to work out.
        let begins = |(left, room), widest| left + column(room, widest).0;
        let from = |widest| [begins(before, widest) - begins(after, widest), 0.0];
        self.margin.messages.snap(from(COLUMN));
        self.margin.line.snap(from(crate::line::WIDEST));
        self.margin.island.snap([stood - stands, 0.0]);
        self.margin.apart = Apart::Set;
        self.wake();
    }

    /// Sends off what was set apart.
    pub fn move_margin(&mut self, tx: &mut Tx) {
        let margin = &mut self.margin;
        match margin.apart {
            Apart::No => {}
            Apart::Drawn(at) if tx.clock() > at => {
                for from in [&margin.messages, &margin.line, &margin.island] {
                    from.set([0.0, 0.0]);
                }
                margin.line_down.set(1.0);
                margin.apart = Apart::No;
            }
            Apart::Set => {
                margin.apart = Apart::Drawn(tx.clock());
                tx.wake_after_key(timers::MARGIN, Duration::ZERO);
            }
            Apart::Drawn(_) => tx.wake_after_key(timers::MARGIN, Duration::ZERO),
        }
    }

    /// Puts away what has nothing left to show.
    pub fn tend_margin(&mut self) {
        if self.margin.tool.is_some_and(|tool| !self.has(tool)) {
            self.change_tool(None);
        }
    }
}

/// Lets something that was set apart glide to where it belongs.
pub fn glides(what: El, from: &Live<[f32; 2]>) -> El {
    what.live_offset(from.smooth_with(Curve::tween(MOVES, GLIDE)))
}

/// Room beside the chat's columns.
pub const BESIDE: f32 = 32.0;
/// Room beside what is in the margin, on the chat's side of it and on the window's.
pub const BEFORE: f32 = 40.0;
pub const AFTER: f32 = 18.0;

/// Where a column in the middle of this much room begins, and how wide it is.
pub fn column(room: f32, widest: f32) -> (f32, f32) {
    let width = (room - 2.0 * BESIDE).min(widest);
    ((room - width) / 2.0, width)
}

pub fn view(app: &App, cx: &Cx<App>) -> Option<El> {
    let tool = app.margin.tool?;
    let theme = &app.look.theme;
    let shade = theme.character.at(0.11, 0.02, 0.82);
    let (about, content) = match tool {
        Tool::Characters => (characters::about(app), characters::view(app)),
        Tool::Lorebooks => (lorebooks::about(app), lorebooks::view(app, cx.window_height())),
        Tool::Personas => (personas::about(app), personas::view(app)),
        Tool::Card => ("Esc closes · the chat stays live".into(), reader::view(app)),
        Tool::Preset => (preset::about(app), preset::view(app, cx)),
        Tool::Memory => (memory::about(app), memory::view(app, cx)),
        Tool::Settings => ("Connections, the look, and your library".into(), settings::view(app)),
        Tool::Inspect => (inspect::about(app), inspect::view(app, cx)),
    };
    let title = match tool {
        Tool::Preset => preset::title(app),
        _ => {
            let font = TextStyle { tracking: -0.48, line_height: 33.6, ..display(32.0, 750.0) };
            let title = match tool {
                Tool::Characters => characters::title(app),
                Tool::Lorebooks => lorebooks::title(app),
                Tool::Personas => personas::title(app),
                _ => tool.name().to_owned(),
            };
            text(title).font(font).color(theme.text).truncate()
        }
    };
    let title = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title)
        .child(text(about).font(body(13.0, 400.0)).color(theme.muted).wrap());
    let close = el()
        .w(34.0)
        .h(34.0)
        .center()
        .radius(17.0)
        .hover_group()
        .hover_fill(theme.hover)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .label(format!("Close {}", if tool == Tool::Card { "the card" } else { tool.name() }))
        .on_press(|app: &mut App, tx: &mut Tx| app.open_tool(None, tx))
        .child(icon(&icons::CLOSE, icons::SMALL, theme.muted).group_color(theme.text));
    // What is on the chat's side of it, and what is on the window's.
    let right = tool.side() == Side::Right;
    let [before, after] = if right { [48.0, 22.0] } else { [22.0, 48.0] };
    let head = row().w_full().items_start().gap(12.0).pt(84.0).pr(after).pb(10.0).pl(before);
    let insertion = Effect { offset: Vec2::new(if right { 24.0 } else { -24.0 }, 0.0), ..Effect::opacity(0.0) };
    let toward = if right { FRAC_PI_2 } else { -FRAC_PI_2 };
    let edge = |here: bool| here.then_some(0.0);
    let shades = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(toward, [(0.0, shade.alpha(0.0)), (0.26, shade), (1.0, shade)])
        .inert();
    let whole = col()
        .key("margin")
        .pin(edge(!right), Some(0.0), edge(right), Some(0.0))
        .w(app.margin.width(cx.window_width()))
        .role("complementary")
        .label_static(tool.name())
        .on_hover_change(|app: &mut App, on, _: &mut Tx| app.margin.pointed = on)
        .on_escape(|app: &mut App, tx: &mut Tx| app.open_tool(None, tx))
        .transition(Transition { insertion, removal: insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.55, GLIDE), Curve::tween(0.25, GLIDE))
        .child(app.steps_aside(shades))
        .child(app.steps_aside(hairline(app, right)))
        .child(app.steps_aside(head.child(title).child(close)))
        .child(app.marks(Area::Tool(tool), content).w_full().grow(1.0).min_h(0.0))
        .child(crate::bar());
    Some(whole)
}

/// The line in the character's colour between the tool and the chat. It comes down from the top.
fn hairline(app: &App, right: bool) -> El {
    let color = app.look.theme.accent_line;
    let none = color.alpha(0.0);
    let from = |here: bool| here.then_some(26.0);
    el().pin(from(right), Some(92.0), from(!right), Some(40.0))
        .w(1.0)
        .origin(0.5, 0.0)
        .live_h_frac(app.margin.line_down.smooth_with(Curve::tween(0.8, SETTLE)))
        .linear_gradient(PI, [(0.0, none), (0.12, color), (0.88, color), (1.0, none)])
        .inert()
}
