/**
 * The writing dots: what plays in a reply's bubble while it waits for words.
 *
 * One accent dot (the hero) sits at the start of a faint row of dots across the line, and plays
 * scenes with them: hopping over them, rippling them, gathering them into shapes. A scene is
 * the line's shapes for t in 0..1, drawn with fresh random parameters each time it plays, and at
 * both ends it is exactly the resting line, so any scene can follow any other without a seam.
 * The director picks what plays next: light tricks from the start, set pieces once the wait has
 * gone on a while, never a scene it played just before. Nothing here knows about the reply.
 *
 * Pure geometry; `WritingDots.tsx` paints it.
 */

/** The canvas height, and the y the row rests on: room above for hops, shapes and fireworks. */
export const LINE_HEIGHT = 60;
export const BASELINE = 40;
const HOME_X = 14;
const HERO_R = 5;
const BEAD_R = 2.2;
const BEAD_GAP = 14;
const FIRST_BEAD = HOME_X + 16;
const EDGE = 6;

/** Set pieces join the draw once the wait has lasted this many seconds. */
export const SET_PIECES_AFTER = 8;
/** The pause after a scene, in seconds; a light trick sometimes runs straight into the next. */
export const BREATHER_SECONDS: [number, number] = [0.2, 0.6];
/** How many of the latest scenes are kept out of the next draw. */
const MEMORY = 4;

export interface Stage {
  width: number;
  home: { x: number; y: number };
  /** The x of each dot in the row, left to right. */
  beads: number[];
}

export type DotShape =
  /** `flash` is how far a row dot has lit from its faint colour toward the accent. */
  | {
      kind: 'disc';
      role: 'hero' | 'bead';
      x: number;
      y: number;
      rx: number;
      ry: number;
      rot: number;
      flash: number;
    }
  /** An open ring, stroked with round ends, in the accent. */
  | {
      kind: 'arc';
      x: number;
      y: number;
      radius: number;
      width: number;
      from: number;
      sweep: number;
    }
  /** Short sparks around a centre, in the accent. */
  | {
      kind: 'rays';
      x: number;
      y: number;
      from: number;
      length: number;
      count: number;
      turn: number;
    };

export function layoutStage(width: number): Stage {
  const w = Math.max(0, width);
  const count = w >= FIRST_BEAD + EDGE ? Math.floor((w - EDGE - FIRST_BEAD) / BEAD_GAP) + 1 : 0;
  return {
    width: w,
    home: { x: HOME_X, y: BASELINE },
    beads: Array.from({ length: count }, (_, i) => FIRST_BEAD + i * BEAD_GAP),
  };
}

// ── Easing ────────────────────────────────────────────────────────────────────────────────

const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const smooth = (t: number) => {
  const c = clamp01(t);
  return c * c * (3 - 2 * c);
};
/** Sine in-out: gentle at both ends. */
const ease = (t: number) => 0.5 - 0.5 * Math.cos(Math.PI * clamp01(t));
/** Where t is within [a, b], as 0..1. */
const seg = (t: number, a: number, b: number) => clamp01((t - a) / (b - a));
/** Rises over the first `edge` of the scene, holds, and falls over the last. */
const plateau = (t: number, edge: number) =>
  t < edge ? smooth(t / edge) : t > 1 - edge ? smooth((1 - t) / edge) : 1;
const bump = (u: number) => (u > 0 && u < 1 ? Math.sin(Math.PI * u) : 0);
const lerp = (a: number, b: number, u: number) => a + (b - a) * u;
/** Item i of n's window, spread so the first starts at `start` and the last ends at `end`. */
const stagger = (t: number, i: number, n: number, start: number, end: number, width: number) => {
  const from = start + (n > 1 ? i / (n - 1) : 0) * (end - start - width);
  return seg(t, from, from + width);
};
const near = (d: number, reach: number) => clamp01(1 - Math.abs(d) / reach);

const between = (random: () => number, lo: number, hi: number) => lo + (hi - lo) * random();
const pick = (random: () => number, lo: number, hi: number) =>
  hi <= lo ? lo : lo + Math.min(hi - lo, Math.floor(random() * (hi - lo + 1)));
const sign = (random: () => number) => (random() < 0.5 ? -1 : 1);

// ── Frames ────────────────────────────────────────────────────────────────────────────────

interface Body {
  x: number;
  y: number;
  rx: number;
  ry: number;
  rot: number;
  flash: number;
}

/** A scene's working frame: start from rest, move things, then emit. */
interface Frame {
  /** Null while the hero is somewhere else entirely (burst, or a ring). */
  hero: Body | null;
  beads: Body[];
  /** Drawn last, in the accent: sparks, twins, rings, rays. */
  extra: DotShape[];
}

const body = (x: number, y: number, r: number): Body => ({ x, y, rx: r, ry: r, rot: 0, flash: 0 });

function resting(stage: Stage): Frame {
  return {
    hero: body(stage.home.x, stage.home.y, HERO_R),
    beads: stage.beads.map((x) => body(x, BASELINE, BEAD_R)),
    extra: [],
  };
}

const disc = (role: 'hero' | 'bead', b: Body): DotShape => ({
  kind: 'disc',
  role,
  x: b.x,
  y: b.y,
  rx: Math.max(0, b.rx),
  ry: Math.max(0, b.ry),
  rot: b.rot,
  flash: clamp01(b.flash),
});

const accentDisc = (x: number, y: number, r: number): DotShape => ({
  kind: 'disc',
  role: 'hero',
  x,
  y,
  rx: r,
  ry: r,
  rot: 0,
  flash: 0,
});

function emit(frame: Frame): DotShape[] {
  const shapes = frame.beads.map((b) => disc('bead', b));
  if (frame.hero) shapes.push(disc('hero', frame.hero));
  return shapes.concat(frame.extra);
}

/** Squash a body by `s` (positive is wider and flatter), keeping it on the line. */
function squash(b: Body, s: number, r: number) {
  b.rx = r * (1 + s);
  b.ry = r * (1 - s);
  b.y += r * s;
}

/** The line at rest: the hero breathing, `phase` in radians, the row still. */
export function restFrame(stage: Stage, phase: number): DotShape[] {
  const frame = resting(stage);
  const scale = 1 - 0.22 * (0.5 - 0.5 * Math.cos(phase));
  if (frame.hero) {
    frame.hero.rx = HERO_R * scale;
    frame.hero.ry = HERO_R * scale;
  }
  return emit(frame);
}

// ── Scenes ────────────────────────────────────────────────────────────────────────────────

type Random = () => number;

interface SceneDef<P> {
  tier: 'light' | 'set';
  /** How long one playing takes, drawn between these. */
  seconds: [number, number];
  /** The row dots the scene needs: a narrow line skips it. */
  minBeads: number;
  params(random: Random, stage: Stage): P;
  play(t: number, stage: Stage, p: P, f: Frame): void;
}

const scene = <P>(def: SceneDef<P>) => def as unknown as SceneDef<unknown>;

const hop = scene({
  tier: 'light',
  seconds: [0.8, 1.1],
  minBeads: 0,
  params: (r) => ({ height: between(r, 8, 13), hops: pick(r, 1, 3) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const phase = p.hops * t;
    const k = Math.min(p.hops - 1, Math.floor(phase));
    const y = -p.height * 0.6 ** k * Math.sin(Math.PI * (phase - k));
    const s = 0.3 * Math.exp((-y * y) / 3) * Math.sqrt(Math.max(0, Math.sin(Math.PI * t)));
    hero.y += y;
    squash(hero, s, HERO_R);
  },
});

const twins = scene({
  tier: 'light',
  seconds: [1.3, 1.7],
  minBeads: 0,
  params: (r) => ({ apart: between(r, 5.5, 7.5), turns: between(r, 1.2, 2) * sign(r) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const swing = Math.max(0, Math.sin(Math.PI * t));
    if (swing < 1e-6) return;
    const angle = p.turns * 2 * Math.PI * smooth(t);
    const size = HERO_R * (1 - 0.3 * Math.sqrt(swing));
    const x = p.apart * swing * Math.cos(angle);
    const y = p.apart * swing * Math.sin(angle) * 0.9;
    const home = { x: hero.x, y: hero.y };
    Object.assign(hero, { x: home.x + x, y: home.y + y, rx: size, ry: size });
    f.extra.push(accentDisc(home.x - x, home.y - y, size));
  },
});

const dash = scene({
  tier: 'light',
  seconds: [0.7, 0.9],
  minBeads: 0,
  params: (r) => ({ stretch: between(r, 6, 9) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const e = Math.sin(Math.PI * t) ** 2;
    hero.rx = HERO_R + p.stretch * e;
    hero.x += hero.rx - HERO_R;
    hero.ry = HERO_R * (1 - 0.35 * e);
    const nose = hero.x + hero.rx;
    const first = f.beads[0];
    if (first) {
      const touch = near(first.x - nose, 6) * e;
      first.x += 3 * touch;
      first.flash = touch;
    }
  },
});

const trio = scene({
  tier: 'light',
  seconds: [1.5, 1.9],
  minBeads: 0,
  params: (r) => ({ spacing: between(r, 7, 8.5), waves: between(r, 2, 3) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const e = plateau(t, 0.25);
    const size = HERO_R * (1 - 0.35 * e);
    const at = (i: number) => ({
      x: hero.x + i * p.spacing * e,
      y: hero.y - 3.5 * Math.sin(2 * Math.PI * (p.waves * t - i * 0.16)) * e,
    });
    if (e > 1e-6) {
      for (const i of [1, 2]) {
        const { x, y } = at(i);
        f.extra.push(accentDisc(x, y, size));
      }
    }
    Object.assign(hero, at(0), { rx: size, ry: size });
  },
});

const ring = scene({
  tier: 'light',
  seconds: [1.3, 1.7],
  minBeads: 0,
  params: (r) => ({ spins: between(r, 1.5, 2.5) * sign(r) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const e = plateau(t, 0.3);
    if (e < 0.02) return;
    f.hero = null;
    f.extra.push({
      kind: 'arc',
      x: hero.x,
      y: hero.y,
      radius: HERO_R / 2 + 4 * e,
      width: HERO_R - (HERO_R - 1.9) * e,
      from: p.spins * 2 * Math.PI * smooth(t) - Math.PI / 2,
      sweep: 2 * Math.PI - 1.7 * e,
    });
  },
});

const pop = scene({
  tier: 'light',
  seconds: [0.9, 1.1],
  minBeads: 0,
  params: (r) => ({ rays: pick(r, 5, 8), turn: r() * Math.PI }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const scale =
      t < 0.3
        ? 1 - smooth(t / 0.3)
        : t < 0.6
          ? 1.4 * smooth((t - 0.3) / 0.3)
          : 1.4 - 0.4 * smooth((t - 0.6) / 0.4);
    hero.rx = HERO_R * scale;
    hero.ry = HERO_R * scale;
    if (t > 0.3 && t < 0.75) {
      const u = (t - 0.3) / 0.45;
      f.extra.push({
        kind: 'rays',
        x: hero.x,
        y: hero.y,
        from: HERO_R + 2 + 5 * u,
        length: 3.5 * (1 - u),
        count: p.rays,
        turn: p.turn,
      });
    }
    f.beads.slice(0, 3).forEach((b, i) => {
      const lit = bump((t - 0.3 - i * 0.05) / 0.45) * (1 - i / 3);
      b.flash = lit;
      b.y -= 2 * lit;
    });
  },
});

const beat = scene({
  tier: 'light',
  seconds: [1, 1.3],
  minBeads: 0,
  params: (r) => ({ strength: between(r, 0.35, 0.65), width: between(r, 0.2, 0.32) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const scale = 1 + 0.55 * bump(t / 0.3) + 0.38 * bump((t - 0.33) / 0.33);
    hero.rx = HERO_R * scale;
    hero.ry = HERO_R * scale;
    const n = f.beads.length;
    f.beads.forEach((b, i) => {
      const pulse = bump(stagger(t, i, n, 0.12, 1, p.width));
      b.rx = b.ry = BEAD_R * (1 + p.strength * pulse);
      b.flash = 0.7 * pulse;
    });
  },
});

const jelly = scene({
  tier: 'light',
  seconds: [0.9, 1.2],
  minBeads: 0,
  params: (r) => ({ wobbles: between(r, 2.5, 3.5), amount: between(r, 0.3, 0.45) }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const w = p.amount * Math.sin(p.wobbles * 2 * Math.PI * t) * (1 - t) * Math.min(1, t * 8);
    hero.rx = HERO_R * (1 + w);
    hero.ry = HERO_R * (1 - w);
  },
});

/** Hops over the first few row dots, one by one, then one big hop home. */
const leapfrog = scene({
  tier: 'light',
  seconds: [1.6, 2.3],
  minBeads: 3,
  params: (r, s) => ({
    count: pick(r, 2, Math.min(5, s.beads.length - 1)),
    height: between(r, 8, 11),
  }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const k = p.count;
    const spots = [s.home.x, ...s.beads.slice(0, k).map((x) => x + BEAD_GAP / 2)];
    const total = k + 1.7;
    const pos = t * total;
    let x: number;
    let y: number;
    let crouch: number;
    if (pos < k) {
      const j = Math.floor(pos);
      const u = pos - j;
      x = lerp(spots[j] ?? s.home.x, spots[j + 1] ?? s.home.x, u);
      y = -p.height * 4 * u * (1 - u);
      crouch = 0.28 * Math.exp((-y * y) / 3) * (j === 0 ? u : 1);
      const cleared = f.beads[j];
      if (cleared) {
        cleared.y += 1.8 * bump(u);
        cleared.flash = bump(u);
      }
    } else if (pos < k + 1.3) {
      const u = (pos - k) / 1.3;
      x = lerp(spots[k] ?? s.home.x, s.home.x, u);
      y = -p.height * 1.4 * 4 * u * (1 - u);
      crouch = 0.28 * Math.exp((-y * y) / 3);
    } else {
      x = s.home.x;
      y = 0;
      crouch = 0.28 * (1 - smooth((pos - k - 1.3) / 0.4));
    }
    hero.x = x;
    hero.y += y;
    squash(hero, crouch, HERO_R);
    if (pos >= k) {
      f.beads.slice(0, k).forEach((b) => {
        b.flash = Math.max(b.flash, 0.5 * near(x - b.x, 8));
      });
    }
  },
});

/** A stomp, and a wave runs down the row. */
const ripple = scene({
  tier: 'light',
  seconds: [1.2, 1.8],
  minBeads: 3,
  params: (r) => ({
    height: between(r, 4, 7),
    width: between(r, 0.18, 0.32),
    echo: r() < 0.4 ? 1 : 0,
  }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    hero.y -= 6 * bump(seg(t, 0, 0.16));
    squash(hero, 0.32 * bump(seg(t, 0.14, 0.28)), HERO_R);
    const n = f.beads.length;
    f.beads.forEach((b, i) => {
      const fade = 1 - 0.5 * (i / Math.max(1, n - 1));
      let lift = bump(stagger(t, i, n, 0.16, p.echo ? 0.8 : 1, p.width)) * fade;
      if (p.echo) lift += 0.5 * bump(stagger(t, i, n, 0.36, 1, p.width)) * fade;
      b.y -= p.height * lift;
      b.ry = BEAD_R * (1 + 0.2 * lift);
      b.flash = 0.7 * Math.min(1, lift);
    });
  },
});

/** Stretches and zooms down the row, lighting it, and zooms back. */
const zip = scene({
  tier: 'light',
  seconds: [1.3, 1.7],
  minBeads: 4,
  params: (r, s) => {
    const n = s.beads.length;
    return { target: pick(r, Math.floor(n * 0.4), n - 1) };
  },
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const tx = s.beads[p.target] ?? s.home.x;
    const at = (u: number) =>
      s.home.x + (tx - s.home.x) * (smooth(seg(u, 0.08, 0.42)) - smooth(seg(u, 0.58, 0.92)));
    const x = at(t);
    const speed = Math.abs(at(t + 0.002) - at(t - 0.002)) / 0.004;
    const stretch = Math.min(1.1, speed / 500);
    hero.x = x;
    hero.rx = HERO_R * (1 + stretch);
    hero.ry = HERO_R * (1 - 0.25 * stretch);
    const reach = t < 0.42 ? x : tx;
    const glow = 1 - smooth(seg(t, 0.5, 0.95));
    for (const b of f.beads) {
      const close = near(x - b.x, 12);
      b.y -= 3 * close;
      b.flash = Math.max(close, b.x <= reach + 1 ? 0.5 * glow : 0);
    }
  },
});

/** A nudge, and the row topples over itself, dot by dot, and maybe back. */
const domino = scene({
  tier: 'light',
  seconds: [1.4, 2.2],
  minBeads: 3,
  params: (r) => ({ height: between(r, 3, 5), back: r() < 0.45 ? 1 : 0 }),
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const nudge = bump(seg(t, 0, 0.14));
    hero.x += 4 * nudge;
    hero.rx = HERO_R * (1 + 0.15 * nudge);
    hero.ry = HERO_R * (1 - 0.15 * nudge);
    if (p.back) hero.y -= 5 * bump(seg(t, 0.88, 1));
    const n = f.beads.length;
    f.beads.forEach((b, i) => {
      const out = bump(stagger(t, i, n, 0.1, p.back ? 0.55 : 0.97, 0.1));
      const home = p.back ? bump(stagger(t, n - 1 - i, n, 0.55, 0.95, 0.1)) : 0;
      b.y -= p.height * (out + home);
      b.x += 2.5 * (out - home);
      b.flash = Math.max(out, home);
    });
  },
});

/** Skips across the line like a stone, each touch rippling the row, then glides home. */
const skip = scene({
  tier: 'light',
  seconds: [1.8, 2.4],
  minBeads: 4,
  params: (r, s) => ({
    skips: pick(r, 3, 5),
    ratio: between(r, 0.55, 0.7),
    reach: between(r, 0.55, 0.9) * ((s.beads.at(-1) ?? s.home.x) - s.home.x),
  }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const lengths = Array.from(
      { length: p.skips },
      (_, j) => ((p.reach * (1 - p.ratio)) / (1 - p.ratio ** p.skips)) * p.ratio ** j,
    );
    const times = lengths.map((l) => Math.sqrt(l));
    const timeTotal = times.reduce((a, b) => a + b, 0);
    let start = 0;
    let at = s.home.x;
    let x = s.home.x;
    let y = 0;
    let crouch = 0;
    for (let j = 0; j < p.skips; j++) {
      const span = (0.62 * (times[j] ?? 0)) / timeTotal;
      const len = lengths[j] ?? 0;
      const u = seg(t, start, start + span);
      if (t >= start && t < start + span) {
        x = lerp(at, at + len, u);
        y = -12 * p.ratio ** j * 4 * u * (1 - u);
        crouch = 0.25 * Math.exp((-y * y) / 3) * (j === 0 ? u : 1);
      }
      at += len;
      const touched = start + span;
      const wave = bump(seg(t, touched, touched + 0.16)) * p.ratio ** j;
      for (const b of f.beads) {
        const lift = 3.5 * wave * Math.exp(-(((b.x - at) / 12) ** 2));
        b.y -= lift;
        b.flash = Math.max(b.flash, Math.min(1, lift / 2));
      }
      start = touched;
    }
    if (t >= 0.62) {
      const u = seg(t, 0.66, 1);
      x = lerp(at, s.home.x, ease(u));
      y = -2 * Math.abs(Math.sin(3 * Math.PI * u)) * (1 - u);
      crouch = 0.25 * (1 - smooth(seg(t, 0.62, 0.7)));
      hero.rx = HERO_R;
    }
    hero.x = x;
    hero.y += y;
    squash(hero, crouch, HERO_R);
    if (t > 0.66) hero.rx *= 1 + 0.2 * bump(seg(t, 0.66, 1));
  },
});

/**
 * The hero runs down the row and loops back above it; the dots it passes join a wiggling tail,
 * and drop home as the tail passes back over their places.
 */
const snake = scene({
  tier: 'set',
  seconds: [3.4, 4.6],
  minBeads: 6,
  params: (r, s) => {
    const n = s.beads.length;
    return {
      turn: pick(r, Math.min(n - 2, 4), Math.min(n - 2, 16)),
      wiggle: between(r, 2, 3.5),
      speed: between(r, 9, 14),
    };
  },
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const loop = 8;
    const gap = 9;
    const x0 = s.home.x;
    const far = s.beads[p.turn] ?? x0;
    const straight = far - x0;
    const total = 2 * straight + 2 * Math.PI * loop;
    const point = (sigma: number) => {
      const d = Math.max(0, Math.min(total, sigma));
      if (d <= straight) return { x: x0 + d, y: BASELINE };
      if (d <= straight + Math.PI * loop) {
        const a = Math.PI / 2 - (d - straight) / loop;
        return { x: far + loop * Math.cos(a), y: BASELINE - loop + loop * Math.sin(a) };
      }
      if (d <= 2 * straight + Math.PI * loop) {
        return { x: far - (d - straight - Math.PI * loop), y: BASELINE - 2 * loop };
      }
      const a = -Math.PI / 2 - (d - 2 * straight - Math.PI * loop) / loop;
      return { x: x0 + loop * Math.cos(a), y: BASELINE - loop + loop * Math.sin(a) };
    };
    const env = plateau(t, 0.12);
    const wiggle = (sigma: number) =>
      p.wiggle * Math.sin(0.35 * sigma - p.speed * t) * env * (sigma > 0 ? 1 : 0);
    const head = total * ease(t);
    const h = point(head);
    hero.x = h.x;
    hero.y = h.y + wiggle(head);
    f.beads.forEach((b, i) => {
      if (b.x > far - 6) return;
      const reached = b.x - x0 - 4;
      const slot = head - (i + 1) * gap;
      const letGo = straight + Math.PI * loop + (far - b.x);
      const on = smooth((head - reached) / 16) * (1 - smooth((slot - letGo) / 14));
      if (on <= 0) return;
      const q = point(slot);
      const lift = 3 * Math.sin(Math.PI * on);
      b.x = lerp(b.x, q.x, on);
      b.y = lerp(b.y, q.y + wiggle(slot), on) - lift * (1 - on);
      b.rx = b.ry = lerp(BEAD_R, 2.8, on);
      b.flash = 0.6 * on;
    });
  },
});

/** Lifts a few row dots and juggles them, then puts them back. */
const juggle = scene({
  tier: 'set',
  seconds: [3, 4.2],
  minBeads: 4,
  params: (r) => ({ balls: pick(r, 2, 3), throws: pick(r, 3, 5), height: between(r, 11, 16) }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const hand = BASELINE - 9;
    const env = plateau(t, 0.2);
    const pulse = 0.1 * Math.abs(Math.sin(Math.PI * p.throws * p.balls * t)) * env;
    squash(hero, pulse, HERO_R);
    for (let k = 0; k < p.balls; k++) {
      const b = f.beads[k];
      if (!b) continue;
      const phase = (p.throws * t + k / p.balls) % 1;
      let jx: number;
      let jy: number;
      if (phase < 0.65) {
        const u = phase / 0.65;
        jx = s.home.x - 7 + 14 * u;
        jy = hand - p.height * 4 * u * (1 - u);
      } else {
        const u = (phase - 0.65) / 0.35;
        jx = s.home.x + 7 - 14 * u;
        jy = hand + 2 * Math.sin(Math.PI * u);
      }
      const on =
        smooth(seg(t, 0.03 * k, 0.2 + 0.03 * k)) *
        (1 - smooth(seg(t, 0.78 + 0.04 * k, 0.92 + 0.04 * k)));
      b.x = lerp(b.x, jx, on);
      b.y = lerp(b.y, jy, on) - 8 * Math.sin(Math.PI * on);
      b.rx = b.ry = lerp(BEAD_R, 2.8, on);
      b.flash = 0.7 * on;
    }
  },
});

/** Rises, bursts, rains sparks onto the row, and forms again at home. */
const firework = scene({
  tier: 'set',
  seconds: [2.4, 3.2],
  minBeads: 6,
  params: (r, s) => {
    const count = pick(r, 7, 11);
    const last = Math.min(s.beads.length - 1, 12);
    return {
      drift: between(r, 16, 28),
      rays: pick(r, 6, 10),
      turn: r() * Math.PI,
      sparks: Array.from({ length: count }, () => ({
        bead: pick(r, 0, last),
        lift: between(r, 4, 12),
        start: between(r, 0.31, 0.37),
        length: between(r, 0.3, 0.45),
      })),
    };
  },
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const cx = s.home.x + p.drift;
    const cy = BASELINE - 22;
    if (t < 0.34) {
      const e = ease(seg(t, 0.02, 0.28));
      const swell = 0.5 * smooth(seg(t, 0.26, 0.3));
      const scale = t < 0.3 ? 1 - 0.2 * e + swell : 1.3 * (1 - seg(t, 0.3, 0.34));
      hero.x = lerp(s.home.x, cx, e);
      hero.y = lerp(BASELINE, cy, e);
      hero.rx = hero.ry = HERO_R * scale;
      if (scale <= 1e-3) f.hero = null;
    } else if (t < 0.68) {
      f.hero = null;
    } else {
      const scale = smooth(seg(t, 0.68, 0.86)) + 0.3 * bump(seg(t, 0.8, 1));
      hero.rx = hero.ry = HERO_R * scale;
      if (scale <= 1e-3) f.hero = null;
    }
    const u = seg(t, 0.3, 0.52);
    if (u > 0 && u < 1) {
      f.extra.push({
        kind: 'rays',
        x: cx,
        y: cy,
        from: 3 + 9 * u,
        length: 5 * (1 - u),
        count: p.rays,
        turn: p.turn,
      });
    }
    for (const spark of p.sparks) {
      const target = f.beads[spark.bead];
      if (!target) continue;
      const lx = s.beads[spark.bead] ?? cx;
      const v = seg(t, spark.start, spark.start + spark.length);
      if (v > 0 && v < 1) {
        const x = lerp(cx, lx, v);
        const y = (1 - v) ** 2 * cy + 2 * v * (1 - v) * (cy - spark.lift) + v ** 2 * BASELINE;
        f.extra.push(accentDisc(x, y, 1.9 * (1 - v ** 3)));
      }
      const landed = spark.start + spark.length;
      const lit = bump(seg(t, landed, landed + 0.15));
      target.flash = Math.max(target.flash, lit);
      target.y = Math.min(target.y, BASELINE - 2.5 * lit);
    }
  },
});

/** Unit shapes for `morph`, each `k` points, x and y roughly within -1.4..1.4 and -1..1. */
const FORMS: ((k: number) => { x: number; y: number }[])[] = [
  // circle
  (k) =>
    Array.from({ length: k }, (_, q) => {
      const a = (2 * Math.PI * q) / k - Math.PI / 2;
      return { x: Math.cos(a), y: Math.sin(a) };
    }),
  // heart
  (k) =>
    Array.from({ length: k }, (_, q) => {
      const a = (2 * Math.PI * q) / k;
      return {
        x: Math.sin(a) ** 3,
        y:
          -(13 * Math.cos(a) - 5 * Math.cos(2 * a) - 2 * Math.cos(3 * a) - Math.cos(4 * a)) / 16 -
          0.15,
      };
    }),
  // star: points spread evenly along its outline
  (k) => {
    const corners = Array.from({ length: 10 }, (_, i) => {
      const a = (Math.PI * i) / 5 - Math.PI / 2;
      const r = i % 2 ? 0.45 : 1;
      return { x: r * Math.cos(a), y: r * Math.sin(a) + 0.1 };
    });
    return Array.from({ length: k }, (_, q) => {
      const along = (q / k) * 10;
      const i = Math.floor(along);
      const a = corners[i % 10] ?? { x: 0, y: 0 };
      const b = corners[(i + 1) % 10] ?? a;
      return { x: lerp(a.x, b.x, along - i), y: lerp(a.y, b.y, along - i) };
    });
  },
  // infinity
  (k) =>
    Array.from({ length: k }, (_, q) => {
      const a = (2 * Math.PI * q) / k;
      const d = 1 + Math.sin(a) ** 2;
      return { x: (1.4 * Math.cos(a)) / d, y: (1.4 * Math.sin(a) * Math.cos(a)) / d };
    }),
  // spiral
  (k) =>
    Array.from({ length: k }, (_, q) => {
      const u = q / Math.max(1, k - 1);
      const r = 0.15 + 0.85 * u;
      const a = 3.2 * Math.PI * u;
      return { x: r * Math.cos(a), y: r * Math.sin(a) };
    }),
  // smiley: two eyes and a smile
  (k) => [
    { x: -0.4, y: -0.45 },
    { x: 0.4, y: -0.45 },
    ...Array.from({ length: Math.max(0, k - 2) }, (_, q) => {
      const a = lerp(0.15 * Math.PI, 0.85 * Math.PI, q / Math.max(1, k - 3));
      return { x: 0.75 * Math.cos(a), y: 0.05 + 0.6 * Math.sin(a) };
    }),
  ],
];

/** A run of row dots lifts and gathers into a shape, holds it, and flies home. */
const morph = scene({
  tier: 'set',
  seconds: [3.4, 4.5],
  minBeads: 8,
  params: (r, s) => {
    const n = s.beads.length;
    const count = Math.min(n, pick(r, 8, 16));
    const first = pick(r, 0, Math.min(n - count, 6));
    const xs = s.beads.slice(first, first + count);
    const mid = ((xs[0] ?? 0) + (xs.at(-1) ?? 0)) / 2;
    return {
      form: pick(r, 0, FORMS.length - 1),
      first,
      count,
      cx: Math.max(s.home.x + 30, Math.min(s.width - 20, mid)),
      spin: between(r, 0.08, 0.2) * sign(r),
    };
  },
  play(t, _s, p, f) {
    const hero = f.hero as Body;
    const size = 11;
    const cy = BASELINE - 17;
    const points = (FORMS[p.form] ?? FORMS[0])?.(p.count) ?? [];
    points.sort((a, b) => a.x - b.x);
    const hold = bump(seg(t, 0.3, 0.75));
    const tilt = p.spin * Math.sin(2 * Math.PI * 1.5 * t) * hold;
    const breathe = 1 + 0.06 * Math.sin(2 * Math.PI * 2 * t) * hold;
    hero.y -= 5 * Math.abs(Math.sin(4 * Math.PI * seg(t, 0.36, 0.68)));
    for (let q = 0; q < p.count; q++) {
      const b = f.beads[p.first + q];
      const pt = points[q];
      if (!b || !pt) continue;
      const tx = p.cx + size * breathe * (pt.x * Math.cos(tilt) - pt.y * Math.sin(tilt));
      const ty = cy + size * breathe * (pt.x * Math.sin(tilt) + pt.y * Math.cos(tilt));
      const on =
        smooth(stagger(t, q, p.count, 0.04, 0.36, 0.2)) *
        (1 - smooth(stagger(t, q, p.count, 0.68, 0.98, 0.2)));
      b.x = lerp(b.x, tx, on);
      b.y = lerp(b.y, ty, on) - 6 * Math.sin(Math.PI * on);
      b.rx = b.ry = lerp(BEAD_R, 2.7, on);
      b.flash = 0.65 * on;
    }
  },
});

/** One row dot runs off down the line; the hero chases it, catches it, and carries it home. */
const chase = scene({
  tier: 'set',
  seconds: [3, 4],
  minBeads: 6,
  params: (r, s) => {
    const n = s.beads.length;
    const runner = pick(r, 1, Math.min(4, n - 4));
    return { runner, to: pick(r, Math.max(runner + 3, Math.floor(n * 0.5)), n - 1) };
  },
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const runner = f.beads[p.runner];
    const startX = s.beads[p.runner] ?? s.home.x;
    const far = s.beads[p.to] ?? startX;
    if (!runner) return;
    // The hero: chase, catch, carry home.
    if (t < 0.66) {
      const u = seg(t, 0.14, 0.58);
      hero.x = lerp(s.home.x, far - 9, ease(u));
      hero.y -= 4 * Math.abs(Math.sin(7 * Math.PI * u));
      squash(hero, 0.25 * bump(seg(t, 0.56, 0.66)), HERO_R);
    } else {
      const u = seg(t, 0.66, 0.88);
      hero.x = lerp(far - 9, s.home.x, ease(u));
      hero.y -= 3 * Math.abs(Math.sin(5 * Math.PI * u));
    }
    const head = { x: hero.x, y: hero.y - HERO_R - 3.2 };
    // The runner: startle, run, get caught, ride home, hop back to its place.
    if (t < 0.55) {
      const u = seg(t, 0.1, 0.55);
      runner.x = lerp(startX, far, ease(u));
      runner.y -= 5 * bump(seg(t, 0, 0.12)) + 3 * Math.abs(Math.sin(6 * Math.PI * u));
      runner.flash = Math.max(bump(seg(t, 0, 0.12)), 0.4 * Math.sin(Math.PI * u));
    } else if (t < 0.62) {
      runner.x = far;
      runner.flash = bump(seg(t, 0.56, 0.68));
      runner.rx = runner.ry = BEAD_R * (1 + 0.8 * bump(seg(t, 0.56, 0.68)));
    } else if (t < 0.88) {
      const u = seg(t, 0.62, 0.68);
      runner.x = lerp(far, head.x, u);
      runner.y = lerp(BASELINE, head.y, u) - 6 * Math.sin(Math.PI * u);
      runner.rx = runner.ry = lerp(BEAD_R * (1 + 0.8 * bump(seg(t, 0.56, 0.68))), 2.6, u);
      runner.flash = 1 - 0.4 * u;
    } else {
      const u = seg(t, 0.88, 1);
      runner.x = lerp(s.home.x, startX, u);
      runner.y = lerp(BASELINE - HERO_R - 3.2, BASELINE, u) - 10 * 4 * u * (1 - u);
      runner.rx = runner.ry = lerp(2.6, BEAD_R, u);
      runner.flash = 0.6 * (1 - u);
    }
    f.beads.forEach((b, i) => {
      if (i === p.runner) return;
      const close = Math.max(near(runner.x - b.x, 9), near(hero.x - b.x, 9));
      b.y -= 2.5 * close;
      b.flash = 0.6 * close;
    });
  },
});

/** A few row dots rise and orbit the hero, then settle back. */
const orbit = scene({
  tier: 'set',
  seconds: [2.8, 3.8],
  minBeads: 4,
  params: (r, s) => ({
    count: pick(r, 3, Math.min(6, s.beads.length)),
    spins: between(r, 1.5, 3) * sign(r),
  }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const cx = s.home.x + 13;
    const cy = BASELINE - 12;
    const lift = ease(seg(t, 0, 0.2)) * (1 - ease(seg(t, 0.8, 1)));
    hero.x = lerp(s.home.x, cx, lift);
    hero.y = lerp(BASELINE, cy, lift);
    const turn = p.spins * 2 * Math.PI * ease(seg(t, 0.05, 0.95));
    for (let k = 0; k < p.count; k++) {
      const b = f.beads[k];
      if (!b) continue;
      const a = turn + (2 * Math.PI * k) / p.count;
      const on =
        smooth(stagger(t, k, p.count, 0.04, 0.36, 0.2)) *
        (1 - smooth(stagger(t, k, p.count, 0.66, 0.98, 0.2)));
      b.x = lerp(b.x, cx + 12 * Math.cos(a), on);
      b.y = lerp(b.y, cy + 7 * Math.sin(a), on) - 6 * Math.sin(Math.PI * on);
      b.rx = b.ry = lerp(BEAD_R, BEAD_R * (1.15 + 0.35 * Math.sin(a)), on);
      b.flash = 0.6 * on;
    }
  },
});

/** Newton's cradle: a few row dots line up, and the hero swings into them. */
const cradle = scene({
  tier: 'set',
  seconds: [2.8, 3.6],
  minBeads: 4,
  params: (r, s) => ({ balls: pick(r, 3, Math.min(5, s.beads.length - 1)), swings: pick(r, 2, 3) }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const r = 3;
    const gather = smooth(seg(t, 0, 0.15)) * (1 - smooth(seg(t, 0.86, 1)));
    const tau = seg(t, 0.15, 0.85);
    const swing = -0.5 * (1 - 0.5 * tau) * Math.sin(2 * Math.PI * p.swings * tau);
    const left = Math.min(0, swing) * 0.65;
    const right = Math.max(0, swing) * 1.8;
    hero.x += 26 * Math.sin(left);
    hero.y -= 26 * (1 - Math.cos(left));
    const strike = Math.exp(-((swing / 0.06) ** 2)) * bump(tau);
    for (let k = 0; k < p.balls; k++) {
      const b = f.beads[k];
      if (!b) continue;
      const tx = s.home.x + HERO_R + r + 0.3 + k * 2 * r;
      b.x = lerp(b.x, tx, gather);
      b.rx = b.ry = lerp(BEAD_R, r, gather);
      b.flash = 0.8 * strike * gather;
      if (k === p.balls - 1) {
        b.x += 24 * Math.sin(right) * gather;
        b.y -= 24 * (1 - Math.cos(right)) * gather;
        b.flash = Math.max(b.flash, right / 0.9);
      }
    }
  },
});

/** The row rolls into a wave, and the hero surfs it out and back. */
const surf = scene({
  tier: 'set',
  seconds: [3, 4],
  minBeads: 5,
  params: (r, s) => ({
    height: between(r, 4, 6.5),
    length: between(r, 60, 100),
    speed: between(r, 14, 24),
    out: between(r, 0.5, 0.85) * ((s.beads.at(-1) ?? s.home.x) - s.home.x),
  }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const env = plateau(t, 0.18);
    const k = (2 * Math.PI) / p.length;
    const wave = (x: number) => -p.height * Math.sin(k * (x - s.home.x) - p.speed * t) * env;
    const slope = (x: number) => -p.height * k * Math.cos(k * (x - s.home.x) - p.speed * t) * env;
    const x = s.home.x + p.out * (ease(seg(t, 0.12, 0.5)) - ease(seg(t, 0.55, 0.9)));
    hero.x = x;
    hero.y = BASELINE + wave(x) - 3 * env;
    hero.rot = Math.atan(slope(x));
    hero.rx = HERO_R * (1 + 0.25 * env);
    hero.ry = HERO_R * (1 - 0.2 * env);
    for (const b of f.beads) {
      b.y += wave(b.x);
      b.flash = 0.7 * near(x - b.x, 12);
    }
  },
});

/** Row dots hop onto the hero into a tower, wobble, and topple home. */
const stack = scene({
  tier: 'set',
  seconds: [3, 3.8],
  minBeads: 4,
  params: (r, s) => ({
    height: pick(r, 3, Math.min(5, s.beads.length)),
    sway: between(r, 0.8, 1.3),
  }),
  play(t, s, p, f) {
    const hero = f.hero as Body;
    const r = 2.9;
    const sway = p.sway * Math.sin(2 * Math.PI * 2 * seg(t, 0.56, 0.74)) * bump(seg(t, 0.56, 0.74));
    let load = 0;
    for (let k = 0; k < p.height; k++) {
      const b = f.beads[k];
      if (!b) continue;
      const restX = b.x;
      const slotX = s.home.x + sway * k;
      const slotY = BASELINE - HERO_R - r - k * 2 * r;
      const up = seg(t, 0.04 + 0.09 * k, 0.2 + 0.09 * k);
      const fallStart = 0.74 + 0.028 * (p.height - 1 - k);
      const down = seg(t, fallStart, fallStart + 0.14);
      const on = smooth(up) * (1 - smooth(down));
      load += on;
      if (down > 0) {
        b.x = lerp(slotX, restX, ease(down));
        b.y = lerp(slotY, BASELINE, down * down) - 6 * Math.sin(Math.PI * down);
        b.rx = b.ry = lerp(r, BEAD_R, down);
      } else if (up > 0) {
        const e = ease(up);
        b.x = lerp(restX, slotX, e);
        b.y = lerp(BASELINE, slotY, e) - 8 * 4 * e * (1 - e);
        b.rx = b.ry = lerp(BEAD_R, r, up);
      }
      b.flash = 0.5 * on;
    }
    squash(hero, 0.06 * load, HERO_R);
  },
});

export const SCENES = {
  hop,
  twins,
  dash,
  trio,
  ring,
  pop,
  beat,
  jelly,
  leapfrog,
  ripple,
  zip,
  domino,
  skip,
  snake,
  juggle,
  firework,
  morph,
  chase,
  orbit,
  cradle,
  surf,
  stack,
} satisfies Record<string, SceneDef<unknown>>;

export type SceneName = keyof typeof SCENES;
export const SCENE_NAMES = Object.keys(SCENES) as SceneName[];

/** One scene at `t` in 0..1, with the parameters drawn when it started. */
export function sceneFrame(name: SceneName, t: number, stage: Stage, params: unknown): DotShape[] {
  const frame = resting(stage);
  SCENES[name].play(clamp01(t), stage, params, frame);
  return emit(frame);
}

// ── The director ──────────────────────────────────────────────────────────────────────────

export interface Cue {
  name: SceneName;
  params: unknown;
  seconds: number;
  /** The breather after this scene. */
  rest: number;
}

const LIGHT = SCENE_NAMES.filter((name) => SCENES[name].tier === 'light');
const SET = SCENE_NAMES.filter((name) => SCENES[name].tier === 'set');
/** Weighs each set piece so, together, they're about half of every draw once unlocked. */
const SET_WEIGHT = LIGHT.length / SET.length;

/**
 * Picks what plays next. `elapsed` is how long the wait has lasted, in seconds. Random, never
 * a scene from the last few, and only scenes the stage has room for.
 */
export function createDirector(random: Random) {
  const recent: SceneName[] = [];
  return {
    next(elapsed: number, stage: Stage): Cue {
      const eligible = SCENE_NAMES.filter(
        (name) =>
          SCENES[name].minBeads <= stage.beads.length &&
          (SCENES[name].tier === 'light' || elapsed >= SET_PIECES_AFTER),
      );
      const memory = Math.max(0, Math.min(MEMORY, eligible.length - 1));
      const shut = new Set(recent.slice(recent.length - memory));
      const pool = eligible.filter((name) => !shut.has(name));
      const weight = (name: SceneName) => (SCENES[name].tier === 'set' ? SET_WEIGHT : 1);
      let roll = random() * pool.reduce((sum, name) => sum + weight(name), 0);
      let name: SceneName = pool.at(-1) ?? 'hop';
      for (const candidate of pool) {
        roll -= weight(candidate);
        if (roll < 0) {
          name = candidate;
          break;
        }
      }
      recent.push(name);
      if (recent.length > MEMORY) recent.shift();
      const def = SCENES[name];
      const chain = def.tier === 'light' && random() < 0.2;
      return {
        name,
        params: def.params(random, stage),
        seconds: between(random, def.seconds[0], def.seconds[1]),
        rest: chain ? 0 : between(random, BREATHER_SECONDS[0], BREATHER_SECONDS[1]),
      };
    },
  };
}
