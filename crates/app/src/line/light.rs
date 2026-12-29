//! The light the composer stands on: one line of it, in the colour of whoever's turn it is.
//!
//! While nobody writes it is short and dim, and breathes. While somebody does, it is all there, with
//! a bright spot under the caret, and every key makes it flare a little. Sending flares the whole
//! line once. While a reply is on its way a comet runs along it, slower and dimmer while the model
//! thinks, and then as fast as the words come. When the reply is there the light settles, and when
//! something went wrong it flickers.
//!
//! Like the dots, it is worked out frame by frame and drawn on its own: a key is pressed and a word
//! arrives far too often to build the page again for it.

use std::time::Duration;

use rune::{Color, Easing, El, LiveShape, Shape, ShapeGradient, el};
use wackchatter_engine::Stage;

use crate::theme::{GLIDE, SETTLE, Theme};

const THICK: f32 = 2.0;
/// How far it shines around the line.
const BESIDE: f32 = 80.0;
const ABOVE: f32 = 66.0;
const BELOW: f32 = 40.0;

/// How bright the line is and how much of it there is, while nobody writes.
const DIM: f32 = 0.4;
const SHORT: f32 = 0.5;
/// How much brighter a breath makes it, how long one takes, and how often it is drawn meanwhile:
/// more would only cost, and look the same.
const BREATH: f32 = 0.2;
const BREATHS: f64 = 5.5;
const BREATH_FRAME: Duration = Duration::from_millis(100);

/// The comet: how long it is, where it starts, and how it goes there and back.
const COMET: f32 = 140.0;
const START: f32 = -60.0;
const THERE: Easing = Easing::cubic(0.45, 0.0, 0.55, 1.0);
/// From the left to the right. Rune draws a gradient at an angle in one piece from stop to stop. One between two points
/// it cuts into a strip for every shade, which made nine thousand pieces of a frame.
const ACROSS: f32 = std::f32::consts::FRAC_PI_2;
/// How far it goes for each letter that arrives, and for one arrival at least and at most.
const PER_LETTER: f32 = 2.4;
const CARRY: [f32; 2] = [4.0, 140.0];

const FLARE: f64 = 0.9;
const ALARM: f64 = 1.4;
/// How bright the line is in each step of a flicker.
const FLICKER: [f32; 5] = [1.0, 0.36, 0.68, 0.74, 0.48];
const FLICKERS: f64 = 0.104;
/// Keys that come faster than this flare together.
const KICKS: f64 = 0.06;

/// What the light goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cue {
    /// Somebody is in the composer, or has left something in it.
    pub active: bool,
    /// Nothing can be sent.
    pub blocked: bool,
    pub reply: Option<Reply>,
    /// Where the caret is, from the left end of the line.
    pub caret: Option<f32>,
    /// The window is behind others, where nobody looks for a breath.
    pub away: bool,
}

/// A reply on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reply {
    /// The character says it, not you.
    pub theirs: bool,
    pub stage: Stage,
    /// How much of it there is.
    pub length: usize,
}

trait Between: Copy + PartialEq {
    fn between(self, to: Self, share: f32) -> Self;
}

impl Between for f32 {
    fn between(self, to: Self, share: f32) -> Self {
        self + (to - self) * share
    }
}

impl Between for Color {
    fn between(self, to: Self, share: f32) -> Self {
        let (from, to) = (self.to_oklab(), to.to_oklab());
        Self::from_oklab(std::array::from_fn(|n| from[n].between(to[n], share)))
    }
}

/// A value on its way to another, as a browser's `transition` does it: it starts from wherever it
/// has got to by then.
#[derive(Clone, Copy, Debug)]
struct Glide<T> {
    from: T,
    to: T,
    since: f64,
    takes: f64,
    by: Easing,
}

impl<T: Between> Glide<T> {
    fn new(value: T, takes: f64, by: Easing) -> Self {
        Self { from: value, to: value, since: f64::NEG_INFINITY, takes, by }
    }

    /// Is there at once.
    fn set(&mut self, value: T) {
        *self = Self::new(value, self.takes, self.by);
    }

    fn go(&mut self, to: T, now: f64) {
        if to != self.to {
            *self = Self { from: self.at(now), to, since: now, ..*self };
        }
    }

    fn at(&self, now: f64) -> T {
        if self.is_there(now) {
            return self.to;
        }
        self.from.between(self.to, self.by.eval(((now - self.since) / self.takes) as f32))
    }

    fn is_there(&self, now: f64) -> bool {
        now - self.since >= self.takes
    }
}

/// The line is this much brighter for a moment.
#[derive(Clone, Copy, Debug)]
struct Flash {
    since: f64,
    from: f32,
    takes: f64,
}

impl Flash {
    fn at(&self, now: f64) -> f32 {
        self.from.between(1.0, Easing::EASE_OUT.eval(((now - self.since) / self.takes) as f32))
    }
}

pub struct Light {
    shape: LiveShape,
    /// When it was first lit, and when it was last moved on.
    began: Option<f64>,
    clock: f64,
    ink: Glide<Color>,
    lit: Glide<f32>,
    wide: Glide<f32>,
    halo: Glide<f32>,
    pool: Glide<f32>,
    /// Since when it breathes.
    rested: f64,
    /// Where the bright spot is, and how much of it is seen.
    spot: Glide<f32>,
    spotted: Glide<f32>,
    /// The same for the comet.
    comet: Glide<f32>,
    trail: Glide<f32>,
    /// How far the reply has got that it runs for, how often it has crossed the line, and how much
    /// of the reply it has carried how far.
    stage: Option<Stage>,
    crossed: f64,
    carried: usize,
    reach: f32,
    kicked: f64,
    flash: Option<Flash>,
    launched: Option<f64>,
    alarmed: Option<f64>,
}

/// The light at one moment.
#[derive(Clone, Copy, Debug)]
struct Frame {
    ink: Color,
    /// There is no light, only this where it would be.
    dashes: Option<Color>,
    lit: f32,
    wide: f32,
    halo: f32,
    breath: f32,
    flash: f32,
    pool: f32,
    /// Where they are, and how much of them is seen.
    spot: (f32, f32),
    comet: (f32, f32),
    /// How wide the flare is, and how much of it is seen.
    flare: (f32, f32),
}

impl Default for Light {
    fn default() -> Self {
        Self {
            shape: LiveShape::default(),
            began: None,
            clock: 0.0,
            ink: Glide::new(Color::WHITE, 0.9, SETTLE),
            lit: Glide::new(DIM, 0.5, Easing::EASE),
            wide: Glide::new(SHORT, 0.8, GLIDE),
            halo: Glide::new(0.0, 0.5, Easing::EASE),
            pool: Glide::new(0.0, 0.6, Easing::EASE),
            rested: 0.0,
            spot: Glide::new(0.0, 0.22, SETTLE),
            spotted: Glide::new(0.0, 0.35, Easing::EASE),
            comet: Glide::new(START, 0.45, SETTLE),
            trail: Glide::new(0.0, 0.4, Easing::EASE),
            stage: None,
            crossed: 0.0,
            carried: 0,
            reach: START,
            kicked: f64::NEG_INFINITY,
            flash: None,
            launched: None,
            alarmed: None,
        }
    }
}

impl Light {
    /// A key was pressed.
    pub fn kick(&mut self, now: f64) {
        if now - self.kicked >= KICKS {
            self.kicked = now;
            self.flash = Some(Flash { since: now, from: 1.55, takes: 0.42 });
        }
    }

    /// Something was sent.
    pub fn launch(&mut self, now: f64) {
        self.launched = Some(now);
    }

    /// Something went wrong.
    pub fn alarm(&mut self, now: f64) {
        self.alarmed = Some(now);
    }

    /// Moves it on to this second of the window's clock, and says how soon it wants to go on.
    /// `still` leaves out everything that only moves.
    pub fn step(&mut self, now: f64, cue: &Cue, width: f32, theme: &Theme, still: bool) -> Option<Duration> {
        let frame = self.frame(now, cue, width, theme, still);
        self.shape.update(|shape| draw(shape, &frame, width));
        let alarm = self.alarmed.map(|since| Duration::from_secs_f64((since + ALARM - now).max(0.0)));
        if still {
            return alarm;
        }
        let glides = [self.lit, self.wide, self.halo, self.pool, self.spot, self.spotted, self.comet, self.trail];
        let runs = matches!(self.stage, Some(Stage::Waiting | Stage::Thinking));
        let moves = runs || alarm.is_some() || self.flash.is_some() || self.launched.is_some();
        if moves || !self.ink.is_there(now) || glides.iter().any(|glide| !glide.is_there(now)) {
            return Some(Duration::ZERO);
        }
        let breathes = self.lit.to != 1.0 && !cue.blocked && !cue.away;
        breathes.then_some(BREATH_FRAME)
    }

    fn frame(&mut self, now: f64, cue: &Cue, width: f32, theme: &Theme, still: bool) -> Frame {
        /// However long the window was away, the comet goes on from where it was.
        const MOST: f64 = 0.05;
        // It starts out as it should be, and doesn't come from anywhere.
        let begins = *self.began.get_or_insert(now) == now;
        let passed = (now - self.clock).clamp(0.0, MOST);
        self.clock = now;
        self.flash = self.flash.filter(|flash| now - flash.since < flash.takes);
        self.launched = self.launched.filter(|since| now - since < FLARE);
        self.alarmed = self.alarmed.filter(|since| now - since < ALARM);

        self.ink.go(if cue.reply.is_some_and(|reply| reply.theirs) { theme.accent } else { theme.me }, now);
        if self.stage.is_some() && cue.reply.is_none() {
            self.flash = Some(Flash { since: now, from: 1.9, takes: 0.9 });
        }
        let settles = self.flash.is_some_and(|flash| flash.takes > 0.5);
        let bright = cue.active || cue.reply.is_some() || self.alarmed.is_some();
        self.wide.go(if bright || settles { 1.0 } else { SHORT }, now);
        self.halo.go(f32::from(u8::from(bright)), now);
        self.pool.go(f32::from(u8::from(bright)), now);
        let mut breath = 0.0;
        if bright {
            self.lit.go(1.0, now);
        } else if self.lit.to == 1.0 {
            self.lit.go(DIM, now);
            self.rested = now;
        } else if self.lit.is_there(now) && !still && !cue.away {
            breath = Easing::EASE_IN_OUT.eval(there_and_back(2.0 * (now - self.rested) / BREATHS));
            // From here it is lit when somebody starts.
            self.lit.set(DIM + BREATH * breath);
        }

        let caret = cue.caret.filter(|_| cue.reply.is_none() && !cue.blocked);
        if let Some(caret) = caret {
            if self.spotted.at(now) == 0.0 { self.spot.set(caret) } else { self.spot.go(caret, now) }
        }
        self.spotted.go(if caret.is_some() { 0.9 } else { 0.0 }, now);
        self.run(now, passed, cue.reply, width);

        if still || begins {
            for glide in [&mut self.lit, &mut self.wide, &mut self.halo, &mut self.pool, &mut self.spotted] {
                glide.set(glide.to);
            }
            self.spot.set(self.spot.to);
            self.ink.set(self.ink.to);
        }
        if still {
            (self.flash, self.launched, breath) = (None, None, 0.0);
            self.trail.set(0.0);
        }
        let flicker =
            self.alarmed.filter(|_| !still).and_then(|since| FLICKER.get(((now - since) / FLICKERS) as usize).copied());
        Frame {
            ink: if self.alarmed.is_some() { theme.danger } else { self.ink.at(now) },
            dashes: cue.blocked.then_some(theme.faint),
            lit: flicker.unwrap_or_else(|| self.lit.at(now)),
            wide: self.wide.at(now),
            halo: self.halo.at(now),
            breath,
            flash: self.flash.map_or(1.0, |flash| flash.at(now)),
            pool: self.pool.at(now),
            spot: (self.spot.at(now), self.spotted.at(now)),
            comet: (self.comet.at(now), self.trail.at(now)),
            flare: self.launched.map_or((0.0, 0.0), |since| flare((now - since) / FLARE)),
        }
    }

    /// Moves the comet.
    fn run(&mut self, now: f64, passed: f64, reply: Option<Reply>, width: f32) {
        if self.stage.is_none() && reply.is_some() {
            (self.crossed, self.carried, self.reach) = (0.0, 0, START);
        }
        self.stage = reply.map(|reply| reply.stage);
        match reply {
            None => self.trail.set(0.0),
            Some(Reply { stage: Stage::Writing, length, .. }) => {
                self.trail.go(1.0, now);
                let arrived = length.saturating_sub(self.carried);
                if arrived == 0 {
                    return;
                }
                self.carried = length;
                let far = (arrived as f32 * PER_LETTER).clamp(CARRY[0], CARRY[1]);
                self.reach += far;
                if self.reach > width + 40.0 {
                    // Off the end, and in again at the start without going back all the way.
                    self.reach = START + far;
                    self.comet.set(START);
                }
                self.comet.go(self.reach, now);
            }
            Some(Reply { stage, .. }) => {
                let (takes, seen) = if stage == Stage::Thinking { (2.8, 0.55) } else { (1.5, 1.0) };
                self.crossed += passed / takes;
                self.comet.set(START + (width - 20.0) * THERE.eval(there_and_back(self.crossed)));
                self.trail.set(seen);
            }
        }
    }

    pub fn view(&self) -> El {
        let all = el().pin(Some(-BESIDE), None, Some(-BESIDE), Some(-BELOW)).h(ABOVE + THICK + BELOW);
        all.live_shape(&self.shape).inert()
    }
}

/// From 0 to 1 in the first second, and back in the next.
fn there_and_back(time: f64) -> f32 {
    let time = time.rem_euclid(2.0);
    (if time < 1.0 { time } else { 2.0 - time }) as f32
}

/// How wide the flare is after this share of it, and how much of it is seen.
fn flare(share: f64) -> (f32, f32) {
    const FULL: f32 = 0.25;
    let share = SETTLE.eval(share as f32);
    if share < FULL {
        return (0.15.between(1.0, share / FULL), share / FULL);
    }
    let gone = (share - FULL) / (1.0 - FULL);
    (1.0.between(1.02, gone), 1.0 - gone)
}

fn draw(shape: Shape, frame: &Frame, width: f32) -> Shape {
    let Frame { ink, lit, wide, .. } = *frame;
    let toward_white = |share: f32| Color::WHITE.between(ink, share);
    if let Some(ink) = frame.dashes {
        const DASH: f32 = 7.0;
        let dashes = (0..(width / (2.0 * DASH)).ceil() as usize).map(|n| n as f32 * 2.0 * DASH);
        return dashes.fold(shape, |shape, at| {
            shape.rounded_rect([BESIDE + at, ABOVE, DASH.min(width - at), THICK], 0.0, ink.alpha(0.75))
        });
    }
    let mut shape = shape;
    if frame.pool > 0.0 {
        let (middle, [across, down]) = ([BESIDE + width / 2.0, ABOVE + THICK], [0.42 * width, 34.0]);
        let pool = [(0.0, ink.alpha(0.2 * frame.pool)), (0.72, ink.alpha(0.0))];
        let rect = [middle[0] - across, middle[1] - down, 2.0 * across, 2.0 * down];
        shape = shape.rect_gradient(rect, ShapeGradient::radial(middle, [across, down], pool));
    }

    let bright = ink.brightness(frame.flash);
    let (left, long) = (BESIDE + width * (1.0 - wide) / 2.0, width * wide);
    let line = [left, ABOVE, long, THICK];
    shape = glow(shape, line, 5.0, bright.alpha(0.35 * frame.breath * lit));
    shape = glow(shape, line, 8.0, bright.alpha(0.55 * frame.halo * lit));
    let beam =
        [(0.0, bright.alpha(0.0)), (0.16, bright.alpha(lit)), (0.84, bright.alpha(lit)), (1.0, bright.alpha(0.0))];
    shape = shape.rect_gradient(line, ShapeGradient::linear_angle(ACROSS, beam));

    let (at, seen) = frame.comet;
    if seen > 0.0 {
        const TALL: f32 = 6.0;
        let (left, top) = (BESIDE + at, ABOVE - 2.0);
        let columns = [left, left + COMET / 2.0, left + COMET];
        shape = cloud(shape, &columns, [top - 4.5, top + TALL + 4.5], 0.5, toward_white(0.8), |x, y| {
            seen * (1.0 - (x - columns[1]).abs() / (COMET / 2.0)) * blurred(y - top, TALL, 1.5)
        });
    }
    let (at, seen) = frame.spot;
    if seen > 0.0 {
        const HALF: [f32; 2] = [55.0, 5.0];
        let (middle, level) = (BESIDE + at, ABOVE + THICK / 2.0);
        let columns: [f32; 11] = std::array::from_fn(|n| middle + HALF[0] * (n as f32 / 5.0 - 1.0));
        shape = cloud(shape, &columns, [level - 10.0, level + 10.0], 0.5, toward_white(0.7), |x, y| {
            seen * spot((x - middle) / HALF[0], y - level, HALF[1])
        });
    }
    let (wide, seen) = frame.flare;
    if seen > 0.0 {
        let line = [BESIDE + width * (1.0 - wide) / 2.0, ABOVE - 1.0, width * wide, THICK + 2.0];
        shape = glow(shape, line, 30.0, ink.alpha(0.45 * seen));
        shape = glow(shape, line, 11.0, ink.alpha(0.8 * seen));
        shape = shape.rounded_rect(line, 2.0, toward_white(0.7).alpha(seen));
    }
    shape
}

/// The bright spot, blurred by two points: how much of it is seen this share of its half to the
/// side, and this far up or down.
fn spot(aside: f32, up: f32, half: f32) -> f32 {
    /// Points from the middle of the blur, and how much each counts.
    const BLUR: [(f32, f32); 7] =
        [(-4.5, 0.024), (-3.0, 0.098), (-1.5, 0.2275), (0.0, 0.301), (1.5, 0.2275), (3.0, 0.098), (4.5, 0.024)];
    let whole = |up: f32| (1.0 - aside.hypot(up / half)).max(0.0);
    BLUR.iter().map(|(off, share)| share * whole(up - off)).sum()
}

/// A bar as its shadow, blurred this much, has it.
fn glow(shape: Shape, [x, y, w, h]: [f32; 4], sigma: f32, color: Color) -> Shape {
    const ROWS: f32 = 24.0;
    let far = f32::min(2.5 * sigma, ABOVE - 4.0);
    let end = |at: f32| [-1.0, -0.6, -0.3, 0.0, 0.3, 0.6, 1.0].map(|share| at + share * far);
    let columns: Vec<f32> = end(x).into_iter().chain(end(x + w)).collect();
    cloud(shape, &columns, [y - far, y + h + far], (h + 2.0 * far) / ROWS, color, |at_x, at_y| {
        color.a * blurred(at_x - x, w, sigma) * blurred(at_y - y, h, sigma)
    })
}

/// How much is left of something this long, this far from where it starts, once it is blurred.
fn blurred(at: f32, long: f32, sigma: f32) -> f32 {
    // The share of a bell curve that lies below this, within a hundredth.
    let below = |z: f32| 1.0 / (1.0 + (-1.702 * z).exp());
    below(at / sigma) - below((at - long) / sigma)
}

/// Something soft, in rows this tall. `alpha` says how much of it there is at the middle of each row
/// at every one of the columns.
fn cloud(
    shape: Shape,
    columns: &[f32],
    [top, bottom]: [f32; 2],
    tall: f32,
    color: Color,
    alpha: impl Fn(f32, f32) -> f32,
) -> Shape {
    /// Less than a screen can show.
    const NOTHING: f32 = 1.0 / 512.0;
    let (Some(first), Some(last)) = (columns.first(), columns.last()) else { return shape };
    let long = last - first;
    (0..((bottom - top) / tall).round() as usize).fold(shape, |shape, row| {
        let y = top + row as f32 * tall;
        let stops: Vec<_> =
            columns.iter().map(|x| ((x - first) / long, color.alpha(alpha(*x, y + tall / 2.0)))).collect();
        if stops.iter().all(|(_, color)| color.a < NOTHING) {
            return shape;
        }
        shape.rect_gradient([*first, y, long, tall], ShapeGradient::linear_angle(ACROSS, stops))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 800.0;
    const WRITING: Cue = Cue { active: true, blocked: false, reply: None, caret: Some(120.0), away: false };

    fn theme() -> Theme {
        Theme::new(&[[220.0, 40.0, 40.0]], &[[40.0, 60.0, 220.0]])
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.005
    }

    /// Goes on frame by frame to this second, and says what is drawn then.
    fn until(light: &mut Light, from: f64, to: f64, cue: &Cue) -> Frame {
        let mut now = from;
        while now < to {
            light.frame(now, cue, WIDTH, &theme(), false);
            now += 1.0 / 60.0;
        }
        light.frame(to, cue, WIDTH, &theme(), false)
    }

    #[test]
    fn it_breathes_while_nobody_writes() {
        let mut light = Light::default();
        let rest = light.frame(0.0, &Cue::default(), WIDTH, &theme(), false);
        assert_eq!((rest.lit, rest.wide, rest.halo, rest.pool), (DIM, SHORT, 0.0, 0.0));
        let full = light.frame(BREATHS / 2.0, &Cue::default(), WIDTH, &theme(), false);
        assert!(near(full.lit, 0.6) && near(full.breath, 1.0), "{full:?}");
        assert!(near(light.frame(BREATHS, &Cue::default(), WIDTH, &theme(), false).lit, DIM));
        // That needs few frames, and none at all where nobody sees them or wants them.
        assert_eq!(light.step(BREATHS, &Cue::default(), WIDTH, &theme(), false), Some(BREATH_FRAME));
        let away = Cue { away: true, ..Cue::default() };
        assert_eq!(light.step(BREATHS, &away, WIDTH, &theme(), false), None);
        assert_eq!(light.step(BREATHS, &Cue::default(), WIDTH, &theme(), true), None);
    }

    #[test]
    fn it_lights_up_for_whoever_writes_and_then_holds_still() {
        let mut light = Light::default();
        light.frame(0.0, &Cue::default(), WIDTH, &theme(), false);
        light.frame(1.0, &Cue::default(), WIDTH, &theme(), false);
        light.frame(1.0, &WRITING, WIDTH, &theme(), false);
        // Half of the half second, by a browser's `ease`.
        let half = light.frame(1.25, &WRITING, WIDTH, &theme(), false);
        let from = DIM + BREATH * Easing::EASE_IN_OUT.eval(2.0 / BREATHS as f32);
        assert!(near(half.lit, from + (1.0 - from) * 0.8024), "{half:?}");
        assert_eq!(half.spot.0, 120.0, "the spot is where the caret is, and didn't come from elsewhere");
        let there = light.frame(1.85, &WRITING, WIDTH, &theme(), false);
        assert_eq!((there.lit, there.wide, there.halo, there.pool, there.spot), (1.0, 1.0, 1.0, 1.0, (120.0, 0.9)));
        assert_eq!(light.step(1.85, &WRITING, WIDTH, &theme(), false), None);
        light.kick(2.0);
        assert!(near(light.frame(2.0, &WRITING, WIDTH, &theme(), false).flash, 1.55));
        assert_eq!(light.step(2.2, &WRITING, WIDTH, &theme(), false), Some(Duration::ZERO));
        assert_eq!(light.step(2.5, &WRITING, WIDTH, &theme(), false), None);
    }

    #[test]
    fn the_comet_runs_until_there_are_words_and_then_goes_with_them() {
        let mut light = Light::default();
        let reply = |stage, length| Cue { reply: Some(Reply { theirs: true, stage, length }), ..Cue::default() };
        let start = light.frame(0.0, &reply(Stage::Waiting, 0), WIDTH, &theme(), false);
        assert_eq!(start.comet, (START, 1.0));
        let there = until(&mut light, 1.0 / 60.0, 1.5, &reply(Stage::Waiting, 0));
        assert!((there.comet.0 - (WIDTH - 80.0)).abs() < 1.0, "{there:?}");
        // It goes on from where it is when the model starts to think, and takes longer.
        let on = until(&mut light, 1.5 + 1.0 / 60.0, 1.6, &reply(Stage::Thinking, 0));
        assert!((on.comet.0 - there.comet.0).abs() < 10.0 && on.comet.1 == 0.55, "{on:?}");

        // Words bring it back to the start, and carry it along from there.
        light.frame(1.7, &reply(Stage::Writing, 20), WIDTH, &theme(), false);
        let carried = light.frame(2.2, &reply(Stage::Writing, 20), WIDTH, &theme(), false);
        assert_eq!(carried.comet, (START + 48.0, 1.0));
        let mut length = 20;
        for n in 0..6 {
            length += 1000;
            light.frame(3.0 + f64::from(n), &reply(Stage::Writing, length), WIDTH, &theme(), false);
        }
        assert_eq!(light.reach, START + 48.0 + 6.0 * CARRY[1], "one arrival never carries it further than that");
        light.frame(9.0, &reply(Stage::Writing, length + 1), WIDTH, &theme(), false);
        assert_eq!(light.reach, START + 48.0 + 6.0 * CARRY[1] + CARRY[0]);
        light.frame(10.0, &reply(Stage::Writing, length + 9000), WIDTH, &theme(), false);
        assert_eq!((light.reach, light.comet.from), (START + CARRY[1], START), "past the end it starts again");

        // The reply is there: no comet, and one soft flare of the whole line.
        let settled = light.frame(11.0, &Cue::default(), WIDTH, &theme(), false);
        assert_eq!((settled.comet.1, settled.wide), (0.0, 1.0));
        assert!(near(settled.flash, 1.9));
    }

    #[test]
    fn a_failure_turns_it_red_for_a_moment() {
        let mut light = Light::default();
        light.frame(0.0, &Cue::default(), WIDTH, &theme(), false);
        light.alarm(1.0);
        let shown: Vec<_> =
            (0..5).map(|n| until(&mut light, 1.0, 1.05 + f64::from(n) * FLICKERS, &Cue::default())).collect();
        assert_eq!(shown.iter().map(|frame| frame.lit).collect::<Vec<_>>(), FLICKER);
        assert!(shown.iter().all(|frame| frame.ink == theme().danger));
        let after = light.frame(1.0 + ALARM, &Cue::default(), WIDTH, &theme(), false);
        assert_eq!(after.ink, theme().me);
        // Somebody who wants nothing to move sees the colour, and not the flicker.
        light.alarm(4.0);
        let still = light.frame(4.1, &Cue::default(), WIDTH, &theme(), true);
        assert_eq!((still.ink, still.lit), (theme().danger, 1.0));
        assert!(light.step(4.1, &Cue::default(), WIDTH, &theme(), true).is_some_and(|wait| !wait.is_zero()));
    }

    #[test]
    fn its_colour_goes_over_to_whoever_speaks() {
        let mut light = Light::default();
        let theme = theme();
        light.frame(0.0, &WRITING, WIDTH, &theme, false);
        let theirs = Reply { theirs: true, stage: Stage::Waiting, length: 0 };
        let speaking = Cue { reply: Some(theirs), ..WRITING };
        assert_eq!(light.frame(1.0, &speaking, WIDTH, &theme, false).ink.hex(), theme.me.hex());
        let between = light.frame(1.1, &speaking, WIDTH, &theme, false).ink;
        assert!(between != theme.me && between != theme.accent);
        assert_eq!(light.frame(1.9, &speaking, WIDTH, &theme, false).ink.hex(), theme.accent.hex());
        // What is written for you is yours.
        let yours = Cue { reply: Some(Reply { theirs: false, ..theirs }), ..WRITING };
        assert_eq!(light.frame(2.8, &yours, WIDTH, &theme, false).ink.hex(), theme.accent.hex());
        assert_eq!(light.frame(3.7, &yours, WIDTH, &theme, false).ink.hex(), theme.me.hex());
    }

    /// It is drawn sixty times a second while somebody writes. Past a thousand pieces that changed, Rune draws the whole
    /// window again for it.
    #[test]
    fn all_of_it_together_is_drawn_in_few_pieces() {
        fn page(shape: &LiveShape, _: &mut rune::Cx<LiveShape>) -> El {
            el().w_full().h_full().child(el().absolute(0.0, 0.0).w(WIDTH + 2.0 * BESIDE).h(200.0).live_shape(shape))
        }
        let frame = Frame {
            ink: theme().accent,
            dashes: None,
            lit: 1.0,
            wide: 1.0,
            halo: 1.0,
            breath: 0.2,
            flash: 1.0,
            pool: 1.0,
            spot: (120.0, 1.0),
            comet: (400.0, 1.0),
            flare: (0.0, 0.0),
        };
        let shape = LiveShape::default();
        shape.set(draw(Shape::new(), &frame, WIDTH));
        let size = (1200.0, 200.0);
        let spec = rune::AppSpec::without_init("The light", size, page).with_init(move || shape);
        let mut window = spec.headless_runtime(size, rune::Env::new(true, 2.0));
        window.frame(1.0 / 60.0);
        let pieces = window.instances().len();
        assert!((100..1000).contains(&pieces), "{pieces}");
    }
}
