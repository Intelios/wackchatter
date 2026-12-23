//! The writing dots: what plays where a reply will be, for as long as it waits for words.
//!
//! One bright dot sits at the start of a faint row of them, and plays scenes: it hops over the
//! others, ripples them, gathers them into shapes. What comes next is picked by chance, the longer
//! pieces only once the wait has gone on a while, and never one it has just played. Nothing here
//! knows anything about the reply.

mod scenes;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::f64::consts::TAU;

use rune::{Color, El, LineCap, LiveShape, Path, el};

use self::scenes::{Play, Random, SCENES, Scene, between};
use crate::theme::Theme;

/// Room for the line, most of it above, for hops and fireworks.
pub const HEIGHT: f32 = 60.0;
/// How far down the dots rest.
const BASELINE: f64 = 40.0;
const HOME: f64 = 14.0;
const HERO: f64 = 5.0;
const BEAD: f64 = 2.2;
const GAP: f64 = 14.0;
const FIRST_BEAD: f64 = HOME + 16.0;
/// What stays free at the right.
const EDGE: f64 = 6.0;

/// How long somebody has to wait for the longer pieces, in seconds.
const LONG_AFTER: f64 = 8.0;
/// The pause after a scene. A short one sometimes runs straight into the next.
const PAUSE: [f64; 2] = [0.2, 0.6];
/// How many of the last scenes don't come again yet.
const MEMORY: usize = 4;

/// The line with everything on it at rest.
#[derive(Clone, Debug)]
pub struct Stage {
    width: f64,
    home: f64,
    beads: Vec<f64>,
}

impl Stage {
    fn new(width: f64) -> Self {
        let room = width - EDGE - FIRST_BEAD;
        let count = if room >= 0.0 { (room / GAP).floor() as usize + 1 } else { 0 };
        Self { width, home: HOME, beads: (0..count).map(|i| FIRST_BEAD + i as f64 * GAP).collect() }
    }

    fn bead(&self, i: usize) -> f64 {
        self.beads[i]
    }

    fn last(&self) -> f64 {
        self.beads.last().copied().unwrap_or(self.home)
    }
}

/// A dot.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    x: f64,
    y: f64,
    rx: f64,
    ry: f64,
    rot: f64,
    /// How far one of the row is lit, from 0 to 1.
    flash: f64,
}

impl Body {
    fn new(x: f64, y: f64, size: f64) -> Self {
        Self { x, y, rx: size, ry: size, rot: 0.0, flash: 0.0 }
    }
}

/// What the line is made of.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Disc {
        hero: bool,
        body: Body,
    },
    /// A ring with a gap in it.
    Arc {
        x: f64,
        y: f64,
        radius: f64,
        width: f64,
        from: f64,
        sweep: f64,
    },
    /// Short lines around a middle.
    Rays {
        x: f64,
        y: f64,
        from: f64,
        length: f64,
        count: usize,
        turn: f64,
    },
}

/// The line at one moment: at rest, until a scene moves things.
pub struct Frame {
    hero: Body,
    /// The bright dot is somewhere else, or something else.
    gone: bool,
    beads: Vec<Body>,
    extra: Vec<Shape>,
}

impl Frame {
    fn rest(stage: &Stage) -> Self {
        Self {
            hero: Body::new(stage.home, BASELINE, HERO),
            gone: false,
            beads: stage.beads.iter().map(|x| Body::new(*x, BASELINE, BEAD)).collect(),
            extra: Vec::new(),
        }
    }

    /// Nothing plays, and the bright one breathes.
    fn breathing(stage: &Stage, phase: f64) -> Self {
        let mut frame = Self::rest(stage);
        let size = HERO * (1.0 - 0.22 * (0.5 - 0.5 * phase.cos()));
        (frame.hero.rx, frame.hero.ry) = (size, size);
        frame
    }

    /// Everything there is to draw, the last on top.
    fn shapes(self) -> impl Iterator<Item = Shape> {
        let disc = |hero: bool, mut body: Body| {
            (body.rx, body.ry, body.flash) = (body.rx.max(0.0), body.ry.max(0.0), body.flash.clamp(0.0, 1.0));
            Shape::Disc { hero, body }
        };
        let hero = (!self.gone).then(|| disc(true, self.hero));
        self.beads.into_iter().map(move |bead| disc(false, bead)).chain(hero).chain(self.extra)
    }
}

/// A scene that is played.
struct Cue {
    #[cfg(test)]
    name: &'static str,
    play: Play,
    seconds: f64,
    /// The pause after it.
    rest: f64,
}

/// Picks what plays next.
#[derive(Default)]
struct Director {
    recent: VecDeque<&'static str>,
}

impl Director {
    fn next(&mut self, random: Random<'_>, waited: f64, stage: &Stage) -> Cue {
        let fits = |scene: &&Scene| scene.beads <= stage.beads.len() && (!scene.long || waited >= LONG_AFTER);
        let mut pool: Vec<&Scene> = SCENES.iter().filter(fits).collect();
        let shut = MEMORY.min(pool.len() - 1);
        pool.retain(|scene| !self.recent.iter().rev().take(shut).any(|name| *name == scene.name));
        // The long ones together come up about as often as the short.
        let long = SCENES.iter().filter(|scene| scene.long).count();
        let weight = |scene: &Scene| if scene.long { (SCENES.len() - long) as f64 / long as f64 } else { 1.0 };
        let mut roll = random() * pool.iter().map(|scene| weight(scene)).sum::<f64>();
        let picked = pool.iter().find(|scene| {
            roll -= weight(scene);
            roll < 0.0
        });
        let scene = picked.or(pool.last()).copied().unwrap_or(&SCENES[0]);
        self.recent.push_back(scene.name);
        if self.recent.len() > MEMORY {
            self.recent.pop_front();
        }
        let runs_on = !scene.long && random() < 0.2;
        Cue {
            #[cfg(test)]
            name: scene.name,
            play: (scene.start)(random, stage),
            seconds: between(random, scene.seconds[0], scene.seconds[1]),
            rest: if runs_on { 0.0 } else { between(random, PAUSE[0], PAUSE[1]) },
        }
    }
}

/// The dots of one reply.
pub struct Dots {
    line: LiveShape,
    stage: Stage,
    director: Director,
    chance: u64,
    /// What plays, and how much of it has.
    playing: Option<(Cue, f64)>,
    rest: f64,
    breath: f64,
    waited: f64,
    /// When they last moved.
    clock: Option<f64>,
}

impl Dots {
    /// Every seed plays something else.
    pub fn new(seed: u64) -> Self {
        Self {
            line: LiveShape::default(),
            stage: Stage::new(0.0),
            director: Director::default(),
            chance: seed,
            playing: None,
            rest: 0.35,
            breath: 0.0,
            waited: 0.0,
            clock: None,
        }
    }

    /// Moves them on to this second of the window's clock. `still` keeps them at rest.
    pub fn step(&mut self, clock: f64, width: f32, theme: &Theme, still: bool) {
        /// However long the window was away, they go on from where they were.
        const MOST: f64 = 0.05;
        if self.stage.width != f64::from(width) {
            let beads = self.stage.beads.len();
            self.stage = Stage::new(f64::from(width));
            // A scene knows how many there are.
            if self.stage.beads.len() != beads {
                self.playing = None;
            }
        }
        let passed = self.clock.map_or(0.0, |before| (clock - before).clamp(0.0, MOST));
        self.clock = Some(clock);
        self.waited += passed;
        let frame = if still { Frame::breathing(&self.stage, 0.0) } else { self.play(passed) };
        self.line.update(|line| frame.shapes().fold(line, |line, shape| draw(line, shape, theme)));
    }

    fn play(&mut self, passed: f64) -> Frame {
        match &mut self.playing {
            Some((cue, along)) => {
                *along += passed / cue.seconds;
                if *along >= 1.0 {
                    (self.rest, self.breath) = (cue.rest, 0.0);
                    self.playing = None;
                }
            }
            None => {
                self.rest -= passed;
                self.breath += passed * 4.5;
                if self.rest <= 0.0 {
                    let chance = &mut self.chance;
                    self.playing = Some((self.director.next(&mut || roll(chance), self.waited, &self.stage), 0.0));
                }
            }
        }
        match &self.playing {
            Some((cue, along)) => {
                let mut frame = Frame::rest(&self.stage);
                (cue.play)(*along, &self.stage, &mut frame);
                frame
            }
            None => Frame::breathing(&self.stage, self.breath),
        }
    }

    pub fn view(&self) -> El {
        el().h(HEIGHT).live_shape(&self.line)
    }
}

/// The next number from 0 up to 1 (splitmix64).
fn roll(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut n = *state;
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn draw(line: rune::Shape, shape: Shape, theme: &Theme) -> rune::Shape {
    const RAY: f32 = 1.5;
    match shape {
        Shape::Disc { hero: true, body } => disc(line, body, theme.accent),
        Shape::Disc { hero: false, body } => {
            let line = disc(line, body, theme.faint.alpha(0.55));
            if body.flash > 0.01 { disc(line, body, theme.accent.alpha(body.flash as f32)) } else { line }
        }
        Shape::Arc { x, y, radius, width, from, sweep } => {
            let ring = Path::arc([x as f32, y as f32], radius as f32, from as f32, (from + sweep) as f32);
            line.stroke_path(&ring, width as f32, LineCap::Round, theme.accent)
        }
        Shape::Rays { x, y, from, length, count, turn } => (0..count).fold(line, |line, i| {
            let (sin, cos) = (i as f64 * TAU / count as f64 + turn).sin_cos();
            let at = |far: f64| [(x + far * cos) as f32, (y + far * sin) as f32];
            line.line(at(from), at(from + length), RAY, LineCap::Round, theme.accent)
        }),
    }
}

fn disc(line: rune::Shape, body: Body, color: Color) -> rune::Shape {
    /// Enough corners for one this small to look round.
    const CORNERS: usize = 36;
    let Body { x, y, rx, ry, rot, .. } = body;
    if (rx - ry).abs() < 1e-3 {
        let [x, y, r] = [x, y, rx].map(|n| n as f32);
        return line.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], r, color);
    }
    let (sin, cos) = rot.sin_cos();
    let corner = |i: usize| {
        let (up, across) = (i as f64 * TAU / CORNERS as f64).sin_cos();
        let (across, up) = (across * rx, up * ry);
        [(x + across * cos - up * sin) as f32, (y + across * sin + up * cos) as f32]
    };
    line.fill((0..CORNERS).map(corner).collect::<Vec<_>>(), color)
}
