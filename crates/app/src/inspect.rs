//! Inspect: every reply of a chat with where its time went, and one of them opened up, down to what
//! was sent for it.

mod replies;
mod reply;
mod sent;
mod times;

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use rune::{Color, Cx, El, LiveShape, LiveText, Pixels, TextStyle, Tx, el, oklcha, row, text};
use wackchatter_engine::Command;
use wackchatter_engine::inspect::{Look, Outcome, Phase, Source, Try, Turn};

pub use self::replies::within;
use self::sent::Sent;
pub use self::times::grouped;
use self::times::seconds;
use crate::app::{App, timers};
use crate::find::{Text, Way};
use crate::margin::Tool;
use crate::theme::{Theme, body, mono};

pub struct Inspect {
    /// The reply somebody picked. Without one it is always the newest.
    picked: Option<Arc<str>>,
    /// The chat its replies are from, and the one that is shown.
    chat: Arc<str>,
    shown: Option<Arc<str>>,
    /// The replies, and a number that is another whenever they are.
    turns: Arc<[Turn]>,
    version: u64,
    /// The column of the strip that the pointer is on.
    pointed: Option<usize>,
    sent: Sent,
    /// How long the reply that is being written has taken, and its bar.
    time: LiveText,
    bar: LiveShape,
}

impl Default for Inspect {
    fn default() -> Self {
        Self {
            picked: None,
            chat: "".into(),
            shown: None,
            turns: Arc::default(),
            version: 0,
            pointed: None,
            sent: Sent::default(),
            time: LiveText::new(""),
            bar: LiveShape::default(),
        }
    }
}

impl Inspect {
    fn look(&self) -> Look {
        self.picked.clone().map_or(Look::Newest, Look::At)
    }

    #[cfg(test)]
    pub fn pointed(&self) -> Option<usize> {
        self.pointed
    }

    /// Unfolds these parts of what was sent, or folds them.
    pub fn unfold(&mut self, parts: &[usize]) {
        parts.iter().for_each(|part| self.sent.turn(*part));
    }

    pub fn say<'a>(&'a self, texts: &mut Vec<Text<'a>>) -> bool {
        self.sent.say(texts)
    }

    /// Unfolds a part of what was sent, for something that was found in it.
    pub fn show(&mut self, block: usize, line: usize, from: usize) -> Way {
        self.sent.show(block, line, from)
    }

    /// The same for the request as it went off.
    pub fn show_piece(&self, piece: usize) -> Way {
        Some(("margin".into(), sent::raw_row(piece)))
    }

    /// Shows the request as it went off, or part by part.
    pub fn show_raw(&mut self, raw: bool) {
        self.sent.raw = raw;
    }
}

impl App {
    /// Starts to look, or stops.
    pub fn begin_inspect(&mut self, on: bool) {
        self.inspect = Inspect::default();
        self.send(Command::Inspect(on.then(|| self.inspect.look())));
    }

    fn pick(&mut self, key: &Arc<str>) {
        let newest = self.inspect.turns.last().map(|turn| &turn.main().key);
        self.inspect.picked = (newest != Some(key)).then(|| Arc::clone(key));
        self.send(Command::Inspect(Some(self.inspect.look())));
        self.tend_inspect();
    }

    /// Takes in what the engine found out about the replies.
    pub fn tend_inspect(&mut self) {
        let Some(inspection) = self.view.inspection.clone().filter(|_| self.margin.tool == Some(Tool::Inspect)) else {
            return;
        };
        let inspect = &mut self.inspect;
        if inspect.chat != inspection.chat {
            inspect.chat = Arc::clone(&inspection.chat);
            // Whatever was picked is in the chat it was picked in.
            if inspect.picked.take().is_some() {
                self.send(Command::Inspect(Some(Look::Newest)));
            }
        }
        let inspect = &mut self.inspect;
        if !Arc::ptr_eq(&inspect.turns, &inspection.turns) {
            inspect.turns = Arc::clone(&inspection.turns);
            inspect.version += 1;
        }
        let shown = inspection.at(&inspect.look()).map(|(_, one)| Arc::clone(&one.key));
        if inspect.shown != shown {
            // Another reply starts with everything folded.
            (inspect.shown, inspect.sent) = (shown, Sent::default());
        }
        let sheet = inspection.sheet.as_ref().filter(|sheet| Some(&sheet.of) == inspect.shown.as_ref());
        inspect.sent.take(sheet);
    }

    /// Keeps the clock of a reply that is being written, and has its bar grow. Says whether anything
    /// else has to be drawn.
    pub fn follow_inspect(&mut self, tx: &mut Tx) -> bool {
        let changed = self.inspect.sent.go_on(tx);
        let live = self.view.chat.as_ref().and_then(|chat| chat.live.as_ref());
        let listed = || self.inspect.turns.iter().rev().any(|turn| turn.main().outcome == Outcome::Live);
        let Some(live) = live.filter(|_| self.margin.tool == Some(Tool::Inspect) && listed()) else { return changed };
        let took = live.since.elapsed().as_secs_f64() * 1000.0;
        self.inspect.time.set_instant(seconds(took));
        let (still, theme, now) = (self.still.get(), &self.look.theme, tx.clock());
        let share = took / times::scale(&self.inspect.turns);
        self.inspect.bar.update(|shape| replies::stripes(shape, share, (!still).then_some(now), theme));
        if tx.window_visible() {
            tx.wake_after_key(timers::INSPECT, if still { Duration::from_millis(100) } else { Duration::ZERO });
        }
        changed
    }
}

/// What is said of it under its name.
pub fn about(app: &App) -> String {
    let Some(inspection) = &app.view.inspection else { return "Every reply, timed, and what it sent".into() };
    let count = inspection.turns.iter().filter(|turn| turn.number.is_some()).count();
    format!("{count} {} in this chat · the last 10 keep their prompt", if count == 1 { "reply" } else { "replies" })
}

pub fn view(app: &App, cx: &Cx<App>) -> El {
    let whole = row().items_stretch().gap(26.0).pt(8.0).pr(18.0).pb(18.0).pl(40.0);
    let Some(inspection) = &app.view.inspection else { return whole };
    let Some((turn, one)) = inspection.at(&app.inspect.look()) else {
        let none = "No replies yet. Send a message and its timeline shows up here.";
        let none = text(none).font(body(13.5, 400.0)).color(app.look.theme.muted).wrap().my(8.0);
        return whole.child(none.grow(1.0).min_w(0.0));
    };
    whole
        .child(replies::view(app, turn, one, cx.env().scale))
        .child(reply::view(app, inspection, turn, one, cx).grow(1.0).min_w(0.0))
}

/// What a reply is called in the list.
fn label(turn: &Turn) -> String {
    match turn.number {
        Some(number) => format!("#{number}"),
        None if turn.main().yours => "you".into(),
        None => "try".into(),
    }
}

/// Small letters that name what is under them.
fn heading(words: impl AsRef<str>, theme: &Theme) -> El {
    let style = TextStyle { tracking: 0.8, ..mono(10.0) };
    text(words.as_ref().to_uppercase()).font(style).color(theme.faint)
}

/// A place that shows a part of a reply's time, in the colour of that part.
fn filled(place: El, phase: Phase, theme: &Theme) -> El {
    match phase {
        Phase::Waiting => place.pixels_tile(&STRIPES, [STRIPE; 2]).pixels_tint(waiting(theme)),
        _ => place.fill(ink(phase, theme)),
    }
}

/// The colour of a part of a reply's time.
fn ink(phase: Phase, theme: &Theme) -> Color {
    match phase {
        Phase::Prompt => theme.character.at(0.72, 0.02, 1.0),
        // Stripes, seen from so far away that they are one.
        Phase::Waiting => waiting(theme).alpha(waiting(theme).a / 2.0),
        Phase::Thinking => oklcha(0.74, 0.12, 285.0, 1.0),
        Phase::Writing => theme.accent,
        Phase::Lore => theme.lore,
        Phase::Memory => memory(),
        Phase::Whole => theme.character.at(0.6, 0.02, 0.45),
    }
}

fn memory() -> Color {
    oklcha(0.82, 0.11, 75.0, 1.0)
}

/// What was changed.
fn edited() -> Color {
    oklcha(0.84, 0.1, 70.0, 1.0)
}

fn waiting(theme: &Theme) -> Color {
    theme.character.at(0.62, 0.03, 0.55)
}

/// Stripes two points wide and two points apart, from the lower left to the upper right.
const STRIPE: f32 = 4.0 * std::f32::consts::SQRT_2;
static STRIPES: LazyLock<Pixels> = LazyLock::new(|| {
    const SIDE: u32 = 12;
    /// Every pixel is looked at in this many places both ways.
    const FINE: u32 = 4;
    let on = |x: u32, y: u32| (x + y + 1) % (SIDE * FINE) < SIDE * FINE / 2;
    let pixels = (0..SIDE * SIDE).flat_map(|n| {
        let (left, top) = ((n % SIDE) * FINE, (n / SIDE) * FINE);
        let count = (0..FINE * FINE).filter(|n| on(left + n % FINE, top + n / FINE)).count() as u32;
        [255, 255, 255, (255 * count / (FINE * FINE)) as u8]
    });
    Pixels::from_rgba(SIDE, SIDE, pixels.collect::<Vec<_>>())
});

/// The colour of what a part of a prompt is about.
pub fn tone(source: Source, theme: &Theme) -> Color {
    match source {
        Source::Preset => theme.accent,
        Source::Card => oklcha(0.78, 0.11, 200.0, 1.0),
        Source::You => theme.me,
        Source::Lore => theme.lore,
        Source::Memory => memory(),
        Source::History => theme.character.at(0.62, 0.03, 1.0),
    }
}

/// A small round thing in that colour.
fn dot(source: Source, theme: &Theme) -> El {
    el().w(8.0).h(8.0).radius(4.0).fill(tone(source, theme))
}

/// How a reply ended, in words.
fn ending(one: &Try) -> String {
    match (one.outcome, &one.failure) {
        (Outcome::Failed, Some(why)) => format!("failed · {why}"),
        (Outcome::Failed, None) => "failed".into(),
        (Outcome::Finished, _) => "finished".into(),
        (Outcome::Length, _) => "hit the length limit".into(),
        (Outcome::Stopped, _) => "stopped by you".into(),
        (Outcome::Filtered, _) => "stopped by the provider's filter".into(),
        (Outcome::Cut, _) => "cut short".into(),
        (Outcome::Live, _) => "being written…".into(),
    }
}
