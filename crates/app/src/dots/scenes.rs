//! The scenes the dots play, each with fresh numbers every time. At both ends of one the line is at
//! rest, so any can follow any other without a seam.

use std::f64::consts::{PI, TAU};

use super::{BASELINE, BEAD, Body, Frame, GAP, HERO, Shape, Stage};

/// Numbers from 0 up to 1.
pub type Random<'a> = &'a mut dyn FnMut() -> f64;
/// Moves the dots, some of the way through: from 0 to 1.
pub type Play = Box<dyn Fn(f64, &Stage, &mut Frame)>;

pub struct Scene {
    pub name: &'static str,
    /// A longer piece, which nobody sees who doesn't wait a while.
    pub long: bool,
    /// How many seconds it takes, from one to the other.
    pub seconds: [f64; 2],
    /// How long the row of dots has to be.
    pub beads: usize,
    pub start: fn(Random<'_>, &Stage) -> Play,
}

const fn short(name: &'static str, seconds: [f64; 2], beads: usize, start: fn(Random<'_>, &Stage) -> Play) -> Scene {
    Scene { name, long: false, seconds, beads, start }
}

const fn long(name: &'static str, seconds: [f64; 2], beads: usize, start: fn(Random<'_>, &Stage) -> Play) -> Scene {
    Scene { name, long: true, seconds, beads, start }
}

pub const SCENES: [Scene; 22] = [
    short("hop", [0.8, 1.1], 0, hop),
    short("twins", [1.3, 1.7], 0, twins),
    short("dash", [0.7, 0.9], 0, dash),
    short("trio", [1.5, 1.9], 0, trio),
    short("ring", [1.3, 1.7], 0, ring),
    short("pop", [0.9, 1.1], 0, pop),
    short("beat", [1.0, 1.3], 0, beat),
    short("jelly", [0.9, 1.2], 0, jelly),
    short("leapfrog", [1.6, 2.3], 3, leapfrog),
    short("ripple", [1.2, 1.8], 3, ripple),
    short("zip", [1.3, 1.7], 4, zip),
    short("domino", [1.4, 2.2], 3, domino),
    short("skip", [1.8, 2.4], 4, skip),
    long("snake", [3.4, 4.6], 6, snake),
    long("juggle", [3.0, 4.2], 4, juggle),
    long("firework", [2.4, 3.2], 6, firework),
    long("morph", [3.4, 4.5], 8, morph),
    long("chase", [3.0, 4.0], 6, chase),
    long("orbit", [2.8, 3.8], 4, orbit),
    long("cradle", [2.8, 3.6], 4, cradle),
    long("surf", [3.0, 4.0], 5, surf),
    long("stack", [3.0, 3.8], 4, stack),
];

// How things move.

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Gentle at both ends.
fn ease(t: f64) -> f64 {
    0.5 - 0.5 * (PI * t.clamp(0.0, 1.0)).cos()
}

/// How far `t` is from one point to another.
fn part(t: f64, from: f64, to: f64) -> f64 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// Rises at the start, holds, and falls at the end.
fn plateau(t: f64, edge: f64) -> f64 {
    if t < edge {
        smooth(t / edge)
    } else if t > 1.0 - edge {
        smooth((1.0 - t) / edge)
    } else {
        1.0
    }
}

fn bump(t: f64) -> f64 {
    if t > 0.0 && t < 1.0 { (PI * t).sin() } else { 0.0 }
}

fn mix(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

/// One of `n` that go one after another. The first starts at `start`, and the last is done at `end`.
fn stagger(t: f64, i: usize, n: usize, [start, end, width]: [f64; 3]) -> f64 {
    let along = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.0 };
    let from = start + along * (end - start - width);
    part(t, from, from + width)
}

fn near(distance: f64, reach: f64) -> f64 {
    (1.0 - distance.abs() / reach).clamp(0.0, 1.0)
}

// How the numbers are drawn.

pub fn between(random: Random<'_>, low: f64, high: f64) -> f64 {
    low + (high - low) * random()
}

fn pick(random: Random<'_>, low: usize, high: usize) -> usize {
    if high <= low { low } else { low + ((random() * (high - low + 1) as f64) as usize).min(high - low) }
}

fn sign(random: Random<'_>) -> f64 {
    if random() < 0.5 { -1.0 } else { 1.0 }
}

/// Wider and flatter, and still on the line.
fn squash(body: &mut Body, by: f64, size: f64) {
    body.rx = size * (1.0 + by);
    body.ry = size * (1.0 - by);
    body.y += size * by;
}

fn round(body: &mut Body, size: f64) {
    (body.rx, body.ry) = (size, size);
}

/// Another dot like the first.
fn spark(x: f64, y: f64, size: f64) -> Shape {
    Shape::Disc { hero: true, body: Body::new(x, y, size) }
}

fn hop(r: Random<'_>, _: &Stage) -> Play {
    let height = between(r, 8.0, 13.0);
    let hops = pick(r, 1, 3) as f64;
    Box::new(move |t, _, f| {
        let phase = hops * t;
        let n = phase.floor().min(hops - 1.0);
        let y = -height * 0.6f64.powf(n) * (PI * (phase - n)).sin();
        f.hero.y += y;
        squash(&mut f.hero, 0.3 * (-y * y / 3.0).exp() * (PI * t).sin().max(0.0).sqrt(), HERO);
    })
}

fn twins(r: Random<'_>, _: &Stage) -> Play {
    let apart = between(r, 5.5, 7.5);
    let turns = between(r, 1.2, 2.0) * sign(r);
    Box::new(move |t, _, f| {
        let swing = (PI * t).sin().max(0.0);
        if swing < 1e-6 {
            return;
        }
        let angle = turns * TAU * smooth(t);
        let size = HERO * (1.0 - 0.3 * swing.sqrt());
        let (x, y) = (apart * swing * angle.cos(), apart * swing * angle.sin() * 0.9);
        let home = (f.hero.x, f.hero.y);
        (f.hero.x, f.hero.y) = (home.0 + x, home.1 + y);
        round(&mut f.hero, size);
        f.extra.push(spark(home.0 - x, home.1 - y, size));
    })
}

fn dash(r: Random<'_>, _: &Stage) -> Play {
    let stretch = between(r, 6.0, 9.0);
    Box::new(move |t, _, f| {
        let e = (PI * t).sin().powi(2);
        f.hero.rx = HERO + stretch * e;
        f.hero.x += f.hero.rx - HERO;
        f.hero.ry = HERO * (1.0 - 0.35 * e);
        let nose = f.hero.x + f.hero.rx;
        if let Some(first) = f.beads.first_mut() {
            let touch = near(first.x - nose, 6.0) * e;
            first.x += 3.0 * touch;
            first.flash = touch;
        }
    })
}

fn trio(r: Random<'_>, _: &Stage) -> Play {
    let spacing = between(r, 7.0, 8.5);
    let waves = between(r, 2.0, 3.0);
    Box::new(move |t, _, f| {
        let e = plateau(t, 0.25);
        let size = HERO * (1.0 - 0.35 * e);
        let home = (f.hero.x, f.hero.y);
        let at = |i: f64| (home.0 + i * spacing * e, home.1 - 3.5 * (TAU * (waves * t - i * 0.16)).sin() * e);
        if e > 1e-6 {
            for i in [1.0, 2.0] {
                let (x, y) = at(i);
                f.extra.push(spark(x, y, size));
            }
        }
        (f.hero.x, f.hero.y) = at(0.0);
        round(&mut f.hero, size);
    })
}

fn ring(r: Random<'_>, _: &Stage) -> Play {
    let spins = between(r, 1.5, 2.5) * sign(r);
    Box::new(move |t, _, f| {
        let e = plateau(t, 0.3);
        if e < 0.02 {
            return;
        }
        f.gone = true;
        f.extra.push(Shape::Arc {
            x: f.hero.x,
            y: f.hero.y,
            radius: HERO / 2.0 + 4.0 * e,
            width: HERO - (HERO - 1.9) * e,
            from: spins * TAU * smooth(t) - PI / 2.0,
            sweep: TAU - 1.7 * e,
        });
    })
}

fn pop(r: Random<'_>, _: &Stage) -> Play {
    let rays = pick(r, 5, 8);
    let turn = r() * PI;
    Box::new(move |t, _, f| {
        let scale = if t < 0.3 {
            1.0 - smooth(t / 0.3)
        } else if t < 0.6 {
            1.4 * smooth((t - 0.3) / 0.3)
        } else {
            1.4 - 0.4 * smooth((t - 0.6) / 0.4)
        };
        round(&mut f.hero, HERO * scale);
        if t > 0.3 && t < 0.75 {
            let u = (t - 0.3) / 0.45;
            f.extra.push(Shape::Rays {
                x: f.hero.x,
                y: f.hero.y,
                from: HERO + 2.0 + 5.0 * u,
                length: 3.5 * (1.0 - u),
                count: rays,
                turn,
            });
        }
        for (i, bead) in f.beads.iter_mut().take(3).enumerate() {
            let i = i as f64;
            let lit = bump((t - 0.3 - i * 0.05) / 0.45) * (1.0 - i / 3.0);
            bead.flash = lit;
            bead.y -= 2.0 * lit;
        }
    })
}

fn beat(r: Random<'_>, _: &Stage) -> Play {
    let strength = between(r, 0.35, 0.65);
    let width = between(r, 0.2, 0.32);
    Box::new(move |t, _, f| {
        round(&mut f.hero, HERO * (1.0 + 0.55 * bump(t / 0.3) + 0.38 * bump((t - 0.33) / 0.33)));
        let n = f.beads.len();
        for (i, bead) in f.beads.iter_mut().enumerate() {
            let pulse = bump(stagger(t, i, n, [0.12, 1.0, width]));
            round(bead, BEAD * (1.0 + strength * pulse));
            bead.flash = 0.7 * pulse;
        }
    })
}

fn jelly(r: Random<'_>, _: &Stage) -> Play {
    let wobbles = between(r, 2.5, 3.5);
    let amount = between(r, 0.3, 0.45);
    Box::new(move |t, _, f| {
        let w = amount * (wobbles * TAU * t).sin() * (1.0 - t) * (t * 8.0).min(1.0);
        f.hero.rx = HERO * (1.0 + w);
        f.hero.ry = HERO * (1.0 - w);
    })
}

/// Over the first few dots of the row, one by one, and one big hop home.
fn leapfrog(r: Random<'_>, s: &Stage) -> Play {
    let count = pick(r, 2, (s.beads.len() - 1).min(5));
    let height = between(r, 8.0, 11.0);
    Box::new(move |t, s, f| {
        let k = count as f64;
        let spot = |i: usize| if i == 0 { s.home } else { s.bead(i - 1) + GAP / 2.0 };
        let pos = t * (k + 1.7);
        let crouch = |y: f64| 0.28 * (-y * y / 3.0).exp();
        let (x, y, low);
        if pos < k {
            let j = pos.floor() as usize;
            let u = pos - j as f64;
            x = mix(spot(j), spot(j + 1), u);
            y = -height * 4.0 * u * (1.0 - u);
            low = crouch(y) * if j == 0 { u } else { 1.0 };
            if let Some(cleared) = f.beads.get_mut(j) {
                cleared.y += 1.8 * bump(u);
                cleared.flash = bump(u);
            }
        } else if pos < k + 1.3 {
            let u = (pos - k) / 1.3;
            x = mix(spot(count), s.home, u);
            y = -height * 1.4 * 4.0 * u * (1.0 - u);
            low = crouch(y);
        } else {
            x = s.home;
            y = 0.0;
            low = 0.28 * (1.0 - smooth((pos - k - 1.3) / 0.4));
        }
        f.hero.x = x;
        f.hero.y += y;
        squash(&mut f.hero, low, HERO);
        if pos >= k {
            for bead in f.beads.iter_mut().take(count) {
                bead.flash = bead.flash.max(0.5 * near(x - bead.x, 8.0));
            }
        }
    })
}

/// A stomp, and a wave down the row.
fn ripple(r: Random<'_>, _: &Stage) -> Play {
    let height = between(r, 4.0, 7.0);
    let width = between(r, 0.18, 0.32);
    let echo = r() < 0.4;
    Box::new(move |t, _, f| {
        f.hero.y -= 6.0 * bump(part(t, 0.0, 0.16));
        squash(&mut f.hero, 0.32 * bump(part(t, 0.14, 0.28)), HERO);
        let n = f.beads.len();
        for (i, bead) in f.beads.iter_mut().enumerate() {
            let fade = 1.0 - 0.5 * (i as f64 / (n.max(2) - 1) as f64);
            let mut lift = bump(stagger(t, i, n, [0.16, if echo { 0.8 } else { 1.0 }, width])) * fade;
            if echo {
                lift += 0.5 * bump(stagger(t, i, n, [0.36, 1.0, width])) * fade;
            }
            bead.y -= height * lift;
            bead.ry = BEAD * (1.0 + 0.2 * lift);
            bead.flash = 0.7 * lift.min(1.0);
        }
    })
}

/// Down the row at speed, lighting it, and back.
fn zip(r: Random<'_>, s: &Stage) -> Play {
    let n = s.beads.len();
    let target = pick(r, (n as f64 * 0.4).floor() as usize, n - 1);
    Box::new(move |t, s, f| {
        let far = s.bead(target);
        let at = |u: f64| s.home + (far - s.home) * (smooth(part(u, 0.08, 0.42)) - smooth(part(u, 0.58, 0.92)));
        let x = at(t);
        let stretch = ((at(t + 0.002) - at(t - 0.002)).abs() / 0.004 / 500.0).min(1.1);
        f.hero.x = x;
        f.hero.rx = HERO * (1.0 + stretch);
        f.hero.ry = HERO * (1.0 - 0.25 * stretch);
        let reach = if t < 0.42 { x } else { far };
        let glow = 1.0 - smooth(part(t, 0.5, 0.95));
        for bead in &mut f.beads {
            let close = near(x - bead.x, 12.0);
            bead.y -= 3.0 * close;
            bead.flash = close.max(if bead.x <= reach + 1.0 { 0.5 * glow } else { 0.0 });
        }
    })
}

/// A nudge, and the row topples over itself, and perhaps back.
fn domino(r: Random<'_>, _: &Stage) -> Play {
    let height = between(r, 3.0, 5.0);
    let back = r() < 0.45;
    Box::new(move |t, _, f| {
        let nudge = bump(part(t, 0.0, 0.14));
        f.hero.x += 4.0 * nudge;
        f.hero.rx = HERO * (1.0 + 0.15 * nudge);
        f.hero.ry = HERO * (1.0 - 0.15 * nudge);
        if back {
            f.hero.y -= 5.0 * bump(part(t, 0.88, 1.0));
        }
        let n = f.beads.len();
        for (i, bead) in f.beads.iter_mut().enumerate() {
            let out = bump(stagger(t, i, n, [0.1, if back { 0.55 } else { 0.97 }, 0.1]));
            let home = if back { bump(stagger(t, n - 1 - i, n, [0.55, 0.95, 0.1])) } else { 0.0 };
            bead.y -= height * (out + home);
            bead.x += 2.5 * (out - home);
            bead.flash = out.max(home);
        }
    })
}

/// Across the line like a stone over water, and gliding home.
fn skip(r: Random<'_>, s: &Stage) -> Play {
    let skips = pick(r, 3, 5);
    let ratio = between(r, 0.55, 0.7);
    let reach = between(r, 0.55, 0.9) * (s.last() - s.home);
    Box::new(move |t, s, f| {
        let step = |j: usize| ratio.powi(j as i32);
        let length = |j: usize| reach * (1.0 - ratio) / (1.0 - ratio.powi(skips as i32)) * step(j);
        let time = |j: usize| length(j).sqrt();
        let all: f64 = (0..skips).map(time).sum();
        let low = |y: f64| 0.25 * (-y * y / 3.0).exp();
        let (mut start, mut at) = (0.0, s.home);
        let (mut x, mut y, mut crouch) = (s.home, 0.0, 0.0);
        for j in 0..skips {
            let touched = start + 0.62 * time(j) / all;
            let u = part(t, start, touched);
            if t >= start && t < touched {
                x = mix(at, at + length(j), u);
                y = -12.0 * step(j) * 4.0 * u * (1.0 - u);
                crouch = low(y) * if j == 0 { u } else { 1.0 };
            }
            at += length(j);
            let wave = bump(part(t, touched, touched + 0.16)) * step(j);
            for bead in &mut f.beads {
                let lift = 3.5 * wave * (-((bead.x - at) / 12.0).powi(2)).exp();
                bead.y -= lift;
                bead.flash = bead.flash.max((lift / 2.0).min(1.0));
            }
            start = touched;
        }
        if t >= 0.62 {
            let u = part(t, 0.66, 1.0);
            x = mix(at, s.home, ease(u));
            y = -2.0 * (3.0 * PI * u).sin().abs() * (1.0 - u);
            crouch = 0.25 * (1.0 - smooth(part(t, 0.62, 0.7)));
        }
        f.hero.x = x;
        f.hero.y += y;
        squash(&mut f.hero, crouch, HERO);
        if t > 0.66 {
            f.hero.rx *= 1.0 + 0.2 * bump(part(t, 0.66, 1.0));
        }
    })
}

/// Down the row and back above it. The dots it passes join its tail, and drop home as that passes
/// over their places again.
fn snake(r: Random<'_>, s: &Stage) -> Play {
    let n = s.beads.len();
    let turn = pick(r, (n - 2).min(4), (n - 2).min(16));
    let wiggle = between(r, 2.0, 3.5);
    let speed = between(r, 9.0, 14.0);
    Box::new(move |t, s, f| {
        const LOOP: f64 = 8.0;
        const APART: f64 = 9.0;
        let far = s.bead(turn);
        let straight = far - s.home;
        let total = 2.0 * straight + TAU * LOOP;
        let point = |along: f64| {
            let d = along.min(total).max(0.0);
            let bend = |x: f64, angle: f64| (x + LOOP * angle.cos(), BASELINE - LOOP + LOOP * angle.sin());
            if d <= straight {
                (s.home + d, BASELINE)
            } else if d <= straight + PI * LOOP {
                bend(far, PI / 2.0 - (d - straight) / LOOP)
            } else if d <= 2.0 * straight + PI * LOOP {
                (far - (d - straight - PI * LOOP), BASELINE - 2.0 * LOOP)
            } else {
                bend(s.home, -PI / 2.0 - (d - 2.0 * straight - PI * LOOP) / LOOP)
            }
        };
        let env = plateau(t, 0.12);
        let sway = |along: f64| if along > 0.0 { wiggle * (0.35 * along - speed * t).sin() * env } else { 0.0 };
        let head = total * ease(t);
        let (x, y) = point(head);
        (f.hero.x, f.hero.y) = (x, y + sway(head));
        for (i, bead) in f.beads.iter_mut().enumerate() {
            if bead.x > far - 6.0 {
                continue;
            }
            let reached = bead.x - s.home - 4.0;
            let slot = head - (i + 1) as f64 * APART;
            let let_go = straight + PI * LOOP + (far - bead.x);
            let on = smooth((head - reached) / 16.0) * (1.0 - smooth((slot - let_go) / 14.0));
            if on <= 0.0 {
                continue;
            }
            let (x, y) = point(slot);
            let lift = 3.0 * (PI * on).sin();
            bead.x = mix(bead.x, x, on);
            bead.y = mix(bead.y, y + sway(slot), on) - lift * (1.0 - on);
            round(bead, mix(BEAD, 2.8, on));
            bead.flash = 0.6 * on;
        }
    })
}

/// Lifts a few dots, juggles them, and puts them back.
fn juggle(r: Random<'_>, _: &Stage) -> Play {
    let balls = pick(r, 2, 3);
    let throws = pick(r, 3, 5) as f64;
    let height = between(r, 11.0, 16.0);
    Box::new(move |t, s, f| {
        let hand = BASELINE - 9.0;
        let pulse = 0.1 * (PI * throws * balls as f64 * t).sin().abs() * plateau(t, 0.2);
        squash(&mut f.hero, pulse, HERO);
        for (k, bead) in f.beads.iter_mut().take(balls).enumerate() {
            let k = k as f64;
            let phase = (throws * t + k / balls as f64) % 1.0;
            let (x, y) = if phase < 0.65 {
                let u = phase / 0.65;
                (s.home - 7.0 + 14.0 * u, hand - height * 4.0 * u * (1.0 - u))
            } else {
                let u = (phase - 0.65) / 0.35;
                (s.home + 7.0 - 14.0 * u, hand + 2.0 * (PI * u).sin())
            };
            let on =
                smooth(part(t, 0.03 * k, 0.2 + 0.03 * k)) * (1.0 - smooth(part(t, 0.78 + 0.04 * k, 0.92 + 0.04 * k)));
            bead.x = mix(bead.x, x, on);
            bead.y = mix(bead.y, y, on) - 8.0 * (PI * on).sin();
            round(bead, mix(BEAD, 2.8, on));
            bead.flash = 0.7 * on;
        }
    })
}

/// Rises, bursts, rains sparks on the row, and forms again at home.
fn firework(r: Random<'_>, s: &Stage) -> Play {
    struct Spark {
        bead: usize,
        lift: f64,
        start: f64,
        length: f64,
    }
    let count = pick(r, 7, 11);
    let last = (s.beads.len() - 1).min(12);
    let drift = between(r, 16.0, 28.0);
    let rays = pick(r, 6, 10);
    let turn = r() * PI;
    let sparks: Vec<Spark> = (0..count)
        .map(|_| Spark {
            bead: pick(r, 0, last),
            lift: between(r, 4.0, 12.0),
            start: between(r, 0.31, 0.37),
            length: between(r, 0.3, 0.45),
        })
        .collect();
    Box::new(move |t, s, f| {
        let (cx, cy) = (s.home + drift, BASELINE - 22.0);
        if t < 0.34 {
            let e = ease(part(t, 0.02, 0.28));
            let swell = 0.5 * smooth(part(t, 0.26, 0.3));
            let scale = if t < 0.3 { 1.0 - 0.2 * e + swell } else { 1.3 * (1.0 - part(t, 0.3, 0.34)) };
            f.hero.x = mix(s.home, cx, e);
            f.hero.y = mix(BASELINE, cy, e);
            round(&mut f.hero, HERO * scale);
            f.gone = scale <= 1e-3;
        } else if t < 0.68 {
            f.gone = true;
        } else {
            let scale = smooth(part(t, 0.68, 0.86)) + 0.3 * bump(part(t, 0.8, 1.0));
            round(&mut f.hero, HERO * scale);
            f.gone = scale <= 1e-3;
        }
        let u = part(t, 0.3, 0.52);
        if u > 0.0 && u < 1.0 {
            let (from, length) = (3.0 + 9.0 * u, 5.0 * (1.0 - u));
            f.extra.push(Shape::Rays { x: cx, y: cy, from, length, count: rays, turn });
        }
        for one in &sparks {
            let lands = s.bead(one.bead);
            let v = part(t, one.start, one.start + one.length);
            if v > 0.0 && v < 1.0 {
                let y = (1.0 - v).powi(2) * cy + 2.0 * v * (1.0 - v) * (cy - one.lift) + v.powi(2) * BASELINE;
                f.extra.push(spark(mix(cx, lands, v), y, 1.9 * (1.0 - v.powi(3))));
            }
            let landed = one.start + one.length;
            let lit = bump(part(t, landed, landed + 0.15));
            let bead = &mut f.beads[one.bead];
            bead.flash = bead.flash.max(lit);
            bead.y = bead.y.min(BASELINE - 2.5 * lit);
        }
    })
}

/// A shape as this many points, about as far as 1 from its middle.
type Form = fn(usize) -> Vec<(f64, f64)>;

/// What `morph` gathers into.
const FORMS: [Form; 6] = [circle, heart, star, infinity, spiral, smile];

fn around(n: usize, point: impl Fn(f64) -> (f64, f64)) -> Vec<(f64, f64)> {
    (0..n).map(|q| point(TAU * q as f64 / n as f64)).collect()
}

fn circle(n: usize) -> Vec<(f64, f64)> {
    around(n, |a| ((a - PI / 2.0).cos(), (a - PI / 2.0).sin()))
}

fn heart(n: usize) -> Vec<(f64, f64)> {
    around(n, |a| {
        let y = 13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
        (a.sin().powi(3), -y / 16.0 - 0.15)
    })
}

fn star(n: usize) -> Vec<(f64, f64)> {
    let corner = |i: usize| {
        let a = PI * i as f64 / 5.0 - PI / 2.0;
        let r = if i % 2 == 1 { 0.45 } else { 1.0 };
        (r * a.cos(), r * a.sin() + 0.1)
    };
    let point = |q: usize| {
        let along = q as f64 / n as f64 * 10.0;
        let i = along.floor() as usize;
        let ((ax, ay), (bx, by)) = (corner(i % 10), corner((i + 1) % 10));
        (mix(ax, bx, along - i as f64), mix(ay, by, along - i as f64))
    };
    (0..n).map(point).collect()
}

fn infinity(n: usize) -> Vec<(f64, f64)> {
    around(n, |a| {
        let d = 1.0 + a.sin().powi(2);
        (1.4 * a.cos() / d, 1.4 * a.sin() * a.cos() / d)
    })
}

fn spiral(n: usize) -> Vec<(f64, f64)> {
    let point = |q: usize| {
        let u = q as f64 / (n.max(2) - 1) as f64;
        let (r, a) = (0.15 + 0.85 * u, 3.2 * PI * u);
        (r * a.cos(), r * a.sin())
    };
    (0..n).map(point).collect()
}

fn smile(n: usize) -> Vec<(f64, f64)> {
    let mouth = |q: usize| {
        let a = mix(0.15 * PI, 0.85 * PI, q as f64 / (n.max(4) - 3) as f64);
        (0.75 * a.cos(), 0.05 + 0.6 * a.sin())
    };
    [(-0.4, -0.45), (0.4, -0.45)].into_iter().chain((0..n.saturating_sub(2)).map(mouth)).collect()
}

/// Dots of the row rise into a shape, hold it, and fly home.
fn morph(r: Random<'_>, s: &Stage) -> Play {
    let n = s.beads.len();
    let count = n.min(pick(r, 8, 16));
    let first = pick(r, 0, (n - count).min(6));
    let middle = (s.bead(first) + s.bead(first + count - 1)) / 2.0;
    let mut points = FORMS[pick(r, 0, FORMS.len() - 1)](count);
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cx = middle.min(s.width - 20.0).max(s.home + 30.0);
    let spin = between(r, 0.08, 0.2) * sign(r);
    Box::new(move |t, _, f| {
        let cy = BASELINE - 17.0;
        let hold = bump(part(t, 0.3, 0.75));
        let tilt = spin * (TAU * 1.5 * t).sin() * hold;
        let size = 11.0 * (1.0 + 0.06 * (TAU * 2.0 * t).sin() * hold);
        f.hero.y -= 5.0 * (4.0 * PI * part(t, 0.36, 0.68)).sin().abs();
        for (q, (bead, point)) in f.beads.iter_mut().skip(first).zip(&points).enumerate() {
            let x = cx + size * (point.0 * tilt.cos() - point.1 * tilt.sin());
            let y = cy + size * (point.0 * tilt.sin() + point.1 * tilt.cos());
            let on = smooth(stagger(t, q, count, [0.04, 0.36, 0.2]))
                * (1.0 - smooth(stagger(t, q, count, [0.68, 0.98, 0.2])));
            bead.x = mix(bead.x, x, on);
            bead.y = mix(bead.y, y, on) - 6.0 * (PI * on).sin();
            round(bead, mix(BEAD, 2.7, on));
            bead.flash = 0.65 * on;
        }
    })
}

/// A dot runs off down the line, is chased, caught, and carried home.
fn chase(r: Random<'_>, s: &Stage) -> Play {
    let n = s.beads.len();
    let runner = pick(r, 1, (n - 4).min(4));
    let to = pick(r, (runner + 3).max((n as f64 * 0.5).floor() as usize), n - 1);
    Box::new(move |t, s, f| {
        let (home, start, far) = (s.home, s.bead(runner), s.bead(to));
        let hero = &mut f.hero;
        if t < 0.66 {
            let u = part(t, 0.14, 0.58);
            hero.x = mix(home, far - 9.0, ease(u));
            hero.y -= 4.0 * (7.0 * PI * u).sin().abs();
            squash(hero, 0.25 * bump(part(t, 0.56, 0.66)), HERO);
        } else {
            let u = part(t, 0.66, 0.88);
            hero.x = mix(far - 9.0, home, ease(u));
            hero.y -= 3.0 * (5.0 * PI * u).sin().abs();
        }
        let chaser = hero.x;
        let head = (hero.x, hero.y - HERO - 3.2);
        let run = &mut f.beads[runner];
        let caught = bump(part(t, 0.56, 0.68));
        if t < 0.55 {
            let u = part(t, 0.1, 0.55);
            let startled = bump(part(t, 0.0, 0.12));
            run.x = mix(start, far, ease(u));
            run.y -= 5.0 * startled + 3.0 * (6.0 * PI * u).sin().abs();
            run.flash = startled.max(0.4 * (PI * u).sin());
        } else if t < 0.62 {
            run.x = far;
            run.flash = caught;
            round(run, BEAD * (1.0 + 0.8 * caught));
        } else if t < 0.88 {
            let u = part(t, 0.62, 0.68);
            run.x = mix(far, head.0, u);
            run.y = mix(BASELINE, head.1, u) - 6.0 * (PI * u).sin();
            round(run, mix(BEAD * (1.0 + 0.8 * caught), 2.6, u));
            run.flash = 1.0 - 0.4 * u;
        } else {
            let u = part(t, 0.88, 1.0);
            run.x = mix(home, start, u);
            run.y = mix(BASELINE - HERO - 3.2, BASELINE, u) - 10.0 * 4.0 * u * (1.0 - u);
            round(run, mix(2.6, BEAD, u));
            run.flash = 0.6 * (1.0 - u);
        }
        let at = run.x;
        for (_, bead) in f.beads.iter_mut().enumerate().filter(|(i, _)| *i != runner) {
            let close = near(at - bead.x, 9.0).max(near(chaser - bead.x, 9.0));
            bead.y -= 2.5 * close;
            bead.flash = 0.6 * close;
        }
    })
}

/// A few dots rise, go round, and settle again.
fn orbit(r: Random<'_>, s: &Stage) -> Play {
    let count = pick(r, 3, s.beads.len().min(6));
    let spins = between(r, 1.5, 3.0) * sign(r);
    Box::new(move |t, s, f| {
        let (cx, cy) = (s.home + 13.0, BASELINE - 12.0);
        let lift = ease(part(t, 0.0, 0.2)) * (1.0 - ease(part(t, 0.8, 1.0)));
        f.hero.x = mix(s.home, cx, lift);
        f.hero.y = mix(BASELINE, cy, lift);
        let turn = spins * TAU * ease(part(t, 0.05, 0.95));
        for (k, bead) in f.beads.iter_mut().take(count).enumerate() {
            let a = turn + TAU * k as f64 / count as f64;
            let on = smooth(stagger(t, k, count, [0.04, 0.36, 0.2]))
                * (1.0 - smooth(stagger(t, k, count, [0.66, 0.98, 0.2])));
            bead.x = mix(bead.x, cx + 12.0 * a.cos(), on);
            bead.y = mix(bead.y, cy + 7.0 * a.sin(), on) - 6.0 * (PI * on).sin();
            round(bead, mix(BEAD, BEAD * (1.15 + 0.35 * a.sin()), on));
            bead.flash = 0.6 * on;
        }
    })
}

/// Newton's cradle.
fn cradle(r: Random<'_>, s: &Stage) -> Play {
    let balls = pick(r, 3, (s.beads.len() - 1).min(5));
    let swings = pick(r, 2, 3) as f64;
    Box::new(move |t, s, f| {
        const BALL: f64 = 3.0;
        let gather = smooth(part(t, 0.0, 0.15)) * (1.0 - smooth(part(t, 0.86, 1.0)));
        let along = part(t, 0.15, 0.85);
        let swing = -0.5 * (1.0 - 0.5 * along) * (TAU * swings * along).sin();
        let left = swing.min(0.0) * 0.65;
        let right = swing.max(0.0) * 1.8;
        f.hero.x += 26.0 * left.sin();
        f.hero.y -= 26.0 * (1.0 - left.cos());
        let strike = (-(swing / 0.06).powi(2)).exp() * bump(along);
        for (k, bead) in f.beads.iter_mut().take(balls).enumerate() {
            bead.x = mix(bead.x, s.home + HERO + BALL + 0.3 + k as f64 * 2.0 * BALL, gather);
            round(bead, mix(BEAD, BALL, gather));
            bead.flash = 0.8 * strike * gather;
            if k == balls - 1 {
                bead.x += 24.0 * right.sin() * gather;
                bead.y -= 24.0 * (1.0 - right.cos()) * gather;
                bead.flash = bead.flash.max(right / 0.9);
            }
        }
    })
}

/// The row rolls into a wave, and the first rides it out and back.
fn surf(r: Random<'_>, s: &Stage) -> Play {
    let height = between(r, 4.0, 6.5);
    let length = between(r, 60.0, 100.0);
    let speed = between(r, 14.0, 24.0);
    let out = between(r, 0.5, 0.85) * (s.last() - s.home);
    Box::new(move |t, s, f| {
        let env = plateau(t, 0.18);
        let k = TAU / length;
        let phase = |x: f64| k * (x - s.home) - speed * t;
        let x = s.home + out * (ease(part(t, 0.12, 0.5)) - ease(part(t, 0.55, 0.9)));
        f.hero.x = x;
        f.hero.y = BASELINE - height * phase(x).sin() * env - 3.0 * env;
        f.hero.rot = (-height * k * phase(x).cos() * env).atan();
        f.hero.rx = HERO * (1.0 + 0.25 * env);
        f.hero.ry = HERO * (1.0 - 0.2 * env);
        for bead in &mut f.beads {
            bead.y -= height * phase(bead.x).sin() * env;
            bead.flash = 0.7 * near(x - bead.x, 12.0);
        }
    })
}

/// Dots hop on top of each other into a tower, which sways and topples.
fn stack(r: Random<'_>, s: &Stage) -> Play {
    let height = pick(r, 3, s.beads.len().min(5));
    let sway = between(r, 0.8, 1.3);
    Box::new(move |t, s, f| {
        const BALL: f64 = 2.9;
        let along = part(t, 0.56, 0.74);
        let sway = sway * (TAU * 2.0 * along).sin() * bump(along);
        let mut load = 0.0;
        for (k, bead) in f.beads.iter_mut().take(height).enumerate() {
            let k = k as f64;
            let rest = bead.x;
            let (x, y) = (s.home + sway * k, BASELINE - HERO - BALL - k * 2.0 * BALL);
            let up = part(t, 0.04 + 0.09 * k, 0.2 + 0.09 * k);
            let falls = 0.74 + 0.028 * (height as f64 - 1.0 - k);
            let down = part(t, falls, falls + 0.14);
            let on = smooth(up) * (1.0 - smooth(down));
            load += on;
            if down > 0.0 {
                bead.x = mix(x, rest, ease(down));
                bead.y = mix(y, BASELINE, down * down) - 6.0 * (PI * down).sin();
                round(bead, mix(BALL, BEAD, down));
            } else if up > 0.0 {
                let e = ease(up);
                bead.x = mix(rest, x, e);
                bead.y = mix(BASELINE, y, e) - 8.0 * 4.0 * e * (1.0 - e);
                round(bead, mix(BEAD, BALL, up));
            }
            bead.flash = 0.5 * on;
        }
        squash(&mut f.hero, 0.06 * load, HERO);
    })
}
