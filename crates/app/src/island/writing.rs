//! The island while something is written in the chat on screen: what and by whom, how far it is, the
//! lore that went into it, and the button that stops it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{
    Cursor, Curve, Easing, Effect, El, LiveShape, LiveText, Shape, TextStyle, Transition, Tx, Vec2, el, row, text,
};
use wackchatter_engine::memory::{Recap, Remembering};
use wackchatter_engine::{Act, Command, Live, Remember, Retell, Speaker, Stage, Transcript};
use wackchatter_story::js;
use wackchatter_story::prompt::Kind;

use super::options::count;
use super::others::{self, WIDER, ring};
use super::{HEIGHT, opener, stack};
use crate::app::App;
use crate::controls::QUICK;
use crate::faces::{Size, face};
use crate::icons::{self, icon};
use crate::inspect::grouped;
use crate::popup::Pane;
use crate::theme::{GLIDE, Theme, body};

/// How long the lore is there by name, in seconds, and how many names there is room for.
const NAMED: f64 = 2.2;
const NAMES: usize = 3;

/// The bars: how wide each is, and where it is on its way up and down, in seconds of one.
const BARS: [f64; 5] = [0.0, 0.2, 0.45, 0.7, 0.85];
const BAR: f32 = 3.0;
const WAVE: [f32; 2] = [27.0, 20.0];
const LOWEST: f32 = 0.25;

/// What is being written.
pub enum Doing<'a> {
    Reply(&'a Live),
    Memory(Remembering),
    Recap(&'a Recap),
}

impl<'a> Doing<'a> {
    /// What goes on in the chat, if anything does. A reply is what most people wait for.
    pub fn of(chat: &'a Transcript, recap: Option<&'a Recap>) -> Option<Self> {
        let recap = recap.filter(|recap| recap.ended.is_none()).map(Self::Recap);
        chat.live.as_ref().map(|live| Self::Reply(live)).or(chat.remembering.map(Self::Memory)).or(recap)
    }

    /// How far it is.
    fn count(&self, now: Instant) -> String {
        match self {
            Self::Reply(live) => counted(live, now),
            Self::Memory(so_far) => format!("{} of {}", grouped(so_far.done as u64), count(so_far.of, "message")),
            Self::Recap(recap) if recap.text.is_empty() => "Reading back through the chat".into(),
            Self::Recap(recap) => count(js::words(&recap.text), "word"),
        }
    }
}

/// What is told of the last thing that was written in the chat. It is still there while it fades.
pub struct Telling {
    /// What Stop stops, and what a press beside it opens.
    stops: fn(&mut App, &mut Tx),
    opens: Pane,
    number: u64,
    who: Arc<Speaker>,
    yours: bool,
    label: String,
    lore: Arc<[Arc<str>]>,
    /// Until when the lore is there by name.
    named: Option<f64>,
    count: LiveText,
    bars: LiveShape,
}

impl Default for Telling {
    fn default() -> Self {
        Self {
            stops: |_, _| (),
            opens: Pane::Cast,
            number: 0,
            who: Arc::default(),
            yours: false,
            label: String::new(),
            lore: Arc::default(),
            named: None,
            count: LiveText::new(""),
            bars: LiveShape::default(),
        }
    }
}

impl Telling {
    /// Takes in what is being written, if anything is.
    pub fn follow(&mut self, chat: &Transcript, recap: Option<&Recap>, now: f64) {
        let live = match Doing::of(chat, recap) {
            None => return,
            Some(Doing::Reply(live)) => live,
            Some(other) => {
                if let Doing::Recap(_) = other {
                    self.stops = |app, _| app.send(Command::Recap(Retell::Stop));
                    (self.opens, self.label) = (Pane::Recap, "Writing the recap".into());
                } else {
                    self.stops = |app, _| app.act(Act::Remember(Remember::Stop));
                    (self.opens, self.label) = (Pane::Cast, "Remembering".into());
                }
                (self.yours, self.number, self.lore, self.named) = (false, 0, Arc::default(), None);
                self.who = Arc::clone(&chat.character);
                return;
            }
        };
        self.stops = |app, _| app.act(Act::Stop);
        self.opens = Pane::Cast;
        if self.number != live.number {
            (self.number, self.lore, self.named) = (live.number, Arc::default(), None);
        }
        if self.lore.is_empty() && !live.lore.is_empty() {
            (self.lore, self.named) = (Arc::clone(&live.lore), Some(now + NAMED));
        }
        self.yours = live.kind == Kind::Impersonate;
        let you = chat.persona.as_ref().filter(|_| self.yours);
        self.who = Arc::clone(you.unwrap_or(&chat.character));
        self.label = match live.stage {
            _ if self.yours => format!("Writing as {}", you.map_or("you", |you| &you.name)),
            Stage::Thinking => format!("{} is thinking", chat.character.name),
            Stage::Waiting | Stage::Writing => format!("{} is writing", chat.character.name),
        };
    }

    /// Counts on and moves the bars. Says whether the names have been there long enough, and when to
    /// come back.
    pub fn go_on(&mut self, doing: &Doing<'_>, now: f64, theme: &Theme, still: bool) -> (bool, Duration) {
        self.count.set_instant(doing.count(Instant::now()));
        self.bars.update(|shape| wave(shape, (!still).then_some(now), theme));
        let folded = self.named.is_some_and(|until| now >= until);
        if folded {
            self.named = None;
        }
        (folded, if still { Duration::from_millis(100) } else { Duration::ZERO })
    }
}

#[cfg(test)]
impl Telling {
    pub fn count(&self) -> Arc<str> {
        self.count.get()
    }
}

/// How far a reply is, in words.
fn counted(live: &Live, now: Instant) -> String {
    if let Some(again) = live.again.as_ref().filter(|again| again.at > now && live.stage == Stage::Waiting) {
        let left = again.at.duration_since(now).as_secs_f64().ceil();
        return format!("Trying again in {left} s");
    }
    let took = now.saturating_duration_since(live.since);
    let words = |of: &str| format!("{} word{}{of}", live.words, if live.words == 1 { "" } else { "s" });
    let words = match live.stage {
        Stage::Thinking => words(" of reasoning"),
        Stage::Writing if live.words > 0 => words(""),
        Stage::Waiting | Stage::Writing => "Waiting for the first words".into(),
    };
    format!("{words} · {:.1} s", took.as_secs_f64())
}

/// How tall a bar is, as a share of the whole.
fn height(now: f64, ahead: f64) -> f32 {
    let through = (now + ahead).rem_euclid(1.0);
    let up = (1.0 - (2.0 * through - 1.0).abs()) as f32;
    LOWEST + (1.0 - LOWEST) * Easing::EASE_IN_OUT.eval(up)
}

/// Draws the bars at this moment, or at rest.
fn wave(shape: Shape, now: Option<f64>, theme: &Theme) -> Shape {
    BARS.iter().enumerate().fold(shape, |shape, (n, ahead)| {
        let tall = WAVE[1] * now.map_or(1.0, |now| height(now, *ahead));
        let left = 2.0 * BAR * n as f32;
        shape.rounded_rect([left, (WAVE[1] - tall) / 2.0, BAR, tall], BAR / 2.0, theme.accent)
    })
}

pub fn view(app: &App, on: bool) -> El {
    let theme = &app.look.theme;
    let told = &app.island.telling;
    let still = app.still.get() || !on;
    let who = el()
        .child(face(theme, told.who.portrait.as_deref(), &told.who.name, told.yours, Size::SMALL))
        .child(ring(Size::SMALL.across, 1.5, theme.accent, WIDER, still));
    let bars = el().w(WAVE[0]).h(WAVE[1]).live_shape(&told.bars);
    let label = TextStyle { line_height: 15.5, ..body(13.5, 600.0) };
    let count = TextStyle { line_height: 13.2, ..body(11.5, 400.0) };
    let count = text(&*told.count.get()).font(count).font_features([(*b"tnum", 1)]).color(theme.muted).nowrap();
    let (named, lore) = (told.named.is_some(), !told.lore.is_empty());
    let words = if named {
        names(&told.lore, theme)
    } else {
        stack(text(told.label.as_str()).font(label).color(theme.text).nowrap(), count.live_text_reflow(&told.count))
            .role("status")
    };
    let chip = (lore && !named).then(|| chip(told.lore.len(), theme));
    // Other chats can be opened while this one is written.
    let label = if told.opens == Pane::Recap { "Previously on…" } else { "Chats" };
    let about = opener("chat being written", told.opens).label_static(label).gap(12.0).pl(4.0).pr(6.0);
    let about = about.child(who).child(bars).child(words);
    let ends = row().items_center().gap(6.0).children(chip).child(stop(told.stops, theme));
    row().h(HEIGHT).items_center().gap(6.0).px(6.0).child(about).child(ends).children(others::view(app))
}

/// What went into the reply, by name, for as long as it takes to notice.
fn names(lore: &[Arc<str>], theme: &Theme) -> El {
    let words = body(12.5, 400.0);
    let mut names: Vec<&str> = Vec::new();
    for name in lore.iter().filter(|name| !name.is_empty()) {
        if !names.contains(&&**name) {
            names.push(name);
        }
    }
    let more = names.len().saturating_sub(NAMES);
    names.truncate(NAMES);
    let count = TextStyle { weight: 600.0, ..words };
    let insertion = Effect { offset: Vec2::new(0.0, 6.0), ..Effect::opacity(0.0) };
    row()
        .key("lore names")
        .items_center()
        .gap(8.0)
        .max_w(420.0)
        .px(4.0)
        .child(icon(&icons::BOOK, icons::SMALL, theme.lore))
        .child(text(format!("{} lore", lore.len())).font(count).color(theme.lore).nowrap())
        .child(text(names.join(", ")).font(words).color(theme.soft).truncate().shrink())
        .children((more > 0).then(|| text(format!("+{more}")).font(words).color(theme.faint).nowrap()))
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.45, GLIDE), rune::Anim::INSTANT)
        .enter_in_instant()
}

/// How much went into it, once the names have been read.
fn chip(count: usize, theme: &Theme) -> El {
    let what = if count == 1 { "1 lore entry fired".into() } else { format!("{count} lore entries fired") };
    let insertion = Effect { scale: 0.5, small_scale: true, ..Effect::opacity(0.0) };
    row()
        .key("lore")
        .h(28.0)
        .items_center()
        .gap(5.0)
        .pl(8.0)
        .pr(10.0)
        .radius(14.0)
        .fill(theme.lore_soft)
        .cursor(Cursor::Pointer)
        .label(what.clone())
        .help(what)
        .on_press(|app: &mut App, tx: &mut Tx| app.show_lore(tx))
        .child(icon(&icons::BOOK, icons::TINY, theme.lore))
        .child(text(count.to_string()).font(body(12.0, 600.0)).font_features([(*b"tnum", 1)]).color(theme.lore))
        .transition(Transition { insertion, ..Transition::none() })
        .transition_motion(Curve::tween(0.5, GLIDE), rune::Anim::INSTANT)
        .enter_in_instant()
}

fn stop(stops: fn(&mut App, &mut Tx), theme: &Theme) -> El {
    row()
        .key("stop")
        .h(36.0)
        .items_center()
        .gap(6.0)
        .pl(11.0)
        .pr(14.0)
        .radius(18.0)
        .fill(theme.accent_soft)
        .hover_group()
        .hover_fill(theme.accent)
        .hover_motion(QUICK, QUICK)
        .cursor(Cursor::Pointer)
        .label_static("Stop")
        .on_press(stops)
        .child(rune::icon(&icons::STOP, 14.0).color(theme.accent).group_color(theme.accent_ink))
        .child(text("Stop").font(body(13.0, 600.0)).color(theme.accent).group_color(theme.accent_ink))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_goes_up_and_down_once_a_second() {
        assert_eq!((height(0.0, 0.0), height(0.5, 0.0), height(1.0, 0.0)), (LOWEST, 1.0, LOWEST));
        assert!((height(0.25, 0.0) - 0.625).abs() < 0.001);
        assert_eq!(height(0.3, 0.2), height(0.7, 0.8));
    }
}
