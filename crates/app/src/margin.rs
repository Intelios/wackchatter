//! The margin: a tool set on the page beside the chat, which makes room for it.

use std::f32::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use crate::app::{App, timers};
use crate::controls::QUICK;
use crate::icons::{self, icon};
use crate::inspect;
use crate::theme::{COLUMN, GLIDE, SETTLE, body, display};
use rune::{Anim, Cursor, Curve, Cx, Effect, El, Icon, Live, TextStyle, Transition, Tx, Vec2, col, el, row, text};

/// What can stand there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Inspect,
}

impl Tool {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect",
        }
    }

    pub const fn sign(self) -> &'static Icon {
        match self {
            Self::Inspect => &icons::INSPECT,
        }
    }
}

/// A tool with a lot to show takes this much, as long as this much is left for the chat.
const WIDE: f32 = 880.0;
const LEAST: f32 = 140.0;
/// How long the chat and the island take to move over, in seconds.
const MOVES: f32 = 0.6;

pub struct Margin {
    pub tool: Option<Tool>,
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
        Self { tool: None, messages: there(), line: there(), island: there(), line_down, apart: Apart::No }
    }
}

impl Margin {
    /// How much of a window this wide it takes.
    fn width(&self, window: f32) -> f32 {
        match self.tool {
            Some(Tool::Inspect) => WIDE.min(window - LEAST),
            None => 0.0,
        }
    }

    /// How much of it is left for the chat.
    pub fn leaves(&self, window: f32) -> f32 {
        window - self.width(window)
    }
}

impl App {
    /// Opens a tool, or closes it if it is the one that is open.
    pub fn turn_tool(&mut self, tool: Tool) {
        self.open_tool((self.margin.tool != Some(tool)).then_some(tool));
    }

    pub fn open_tool(&mut self, tool: Option<Tool>) {
        let window = self.window.get();
        let before = self.margin.leaves(window);
        self.margin.tool = tool;
        let after = self.margin.leaves(window);
        // Everything is laid out for its new place at once, and only moves there: a chat whose lines broke anew in
        // every frame would be a lot to look at, and a lot to work out.
        let from = |widest| [column(before, widest).0 - column(after, widest).0, 0.0];
        self.margin.messages.snap(from(COLUMN));
        self.margin.line.snap(from(crate::line::WIDEST));
        let island = |room: f32| room / 2.0 + self.island.aside(room);
        self.margin.island.snap([island(before) - island(after), 0.0]);
        self.margin.line_down.snap(0.0);
        self.margin.apart = Apart::Set;
        self.wake();
        self.begin_inspect(tool == Some(Tool::Inspect));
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

    /// Without a chat there is nothing to stand beside.
    pub fn tend_margin(&mut self) {
        if self.view.chat.is_none() && self.margin.tool.is_some() {
            self.open_tool(None);
        }
    }
}

/// Lets something that was set apart glide to where it belongs.
pub fn glides(what: El, from: &Live<[f32; 2]>) -> El {
    what.live_offset(from.smooth_with(Curve::tween(MOVES, GLIDE)))
}

/// Room beside the chat's columns.
pub const BESIDE: f32 = 32.0;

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
        Tool::Inspect => (inspect::about(app), inspect::view(app, cx)),
    };
    let title = TextStyle { tracking: -0.48, line_height: 33.6, ..display(32.0, 750.0) };
    let title = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(tool.name()).font(title).color(theme.text).truncate())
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
        .label(format!("Close {}", tool.name()))
        .on_press(|app: &mut App, _: &mut Tx| app.open_tool(None))
        .child(icon(&icons::CLOSE, icons::SMALL, theme.muted).group_color(theme.text));
    let head = row().w_full().items_start().gap(12.0).pt(84.0).pr(22.0).pb(10.0).pl(48.0).child(title).child(close);
    let insertion = Effect { offset: Vec2::new(24.0, 0.0), ..Effect::opacity(0.0) };
    let whole = col()
        .key("margin")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(app.margin.width(cx.window_width()))
        .linear_gradient(FRAC_PI_2, [(0.0, shade.alpha(0.0)), (0.26, shade), (1.0, shade)])
        .role("complementary")
        .label_static(tool.name())
        .on_escape(|app: &mut App, _: &mut Tx| app.open_tool(None))
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.55, GLIDE), Anim::INSTANT)
        .child(hairline(app))
        .child(head)
        .child(content.w_full().grow(1.0).min_h(0.0));
    Some(whole)
}

/// The line in the character's colour between the tool and the chat. It comes down from the top.
fn hairline(app: &App) -> El {
    let color = app.look.theme.accent_line;
    let none = color.alpha(0.0);
    el().pin(Some(26.0), Some(92.0), None, Some(40.0))
        .w(1.0)
        .origin(0.5, 0.0)
        .live_h_frac(app.margin.line_down.smooth_with(Curve::tween(0.8, SETTLE)))
        .linear_gradient(PI, [(0.0, none), (0.12, color), (0.88, color), (1.0, none)])
        .inert()
}
