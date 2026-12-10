import { describe, expect, test } from 'bun:test';
import {
  BREATHER_SECONDS,
  createDirector,
  type DotShape,
  LINE_HEIGHT,
  layoutStage,
  restFrame,
  SCENE_NAMES,
  SCENES,
  type SceneName,
  SET_PIECES_AFTER,
  type Stage,
  sceneFrame,
} from './writingDots.ts';

const WIDTHS = [160, 400, 900];

/** A seeded generator, so a failure names a draw that can be replayed. */
function seeded(seed: number) {
  let s = seed;
  return () => {
    s = (s * 16807) % 2147483647;
    return (s - 1) / 2147483646;
  };
}

function expectSameFrame(actual: DotShape[], expected: DotShape[], label: string) {
  expect(actual.length, label).toBe(expected.length);
  actual.forEach((shape, i) => {
    const want = expected[i];
    expect(shape.kind as string, label).toBe(want?.kind ?? 'missing');
    if (shape.kind !== 'disc' || want?.kind !== 'disc') return;
    expect(shape.role, label).toBe(want.role);
    expect(shape.x, label).toBeCloseTo(want.x, 6);
    expect(shape.y, label).toBeCloseTo(want.y, 6);
    expect(shape.rx, label).toBeCloseTo(want.rx, 6);
    expect(shape.ry, label).toBeCloseTo(want.ry, 6);
    expect(shape.rot, label).toBeCloseTo(want.rot, 6);
    expect(shape.flash, label).toBeCloseTo(want.flash, 6);
  });
}

/** Every eligible scene at every width, with a few parameter draws each. */
function* draws(): Generator<{ name: SceneName; stage: Stage; params: unknown; label: string }> {
  for (const width of WIDTHS) {
    const stage = layoutStage(width);
    for (const name of SCENE_NAMES) {
      if (SCENES[name].minBeads > stage.beads.length) continue;
      for (let seed = 1; seed <= 6; seed++) {
        const params = SCENES[name].params(seeded(seed * 7919), stage);
        yield { name, stage, params, label: `${name} @${width} seed ${seed}` };
      }
    }
  }
}

describe('layoutStage', () => {
  test('lays the row inside the width, and leaves a narrow stage with the dot alone', () => {
    for (const width of [...WIDTHS, 1200]) {
      const stage = layoutStage(width);
      expect(stage.beads.length).toBeGreaterThan(5);
      for (const x of stage.beads) {
        expect(x).toBeGreaterThan(stage.home.x);
        expect(x).toBeLessThanOrEqual(width - 6);
      }
    }
    expect(layoutStage(30).beads).toEqual([]);
    expect(layoutStage(0).beads).toEqual([]);
  });
});

describe('scenes', () => {
  test('every scene starts and ends as the resting line, so any one can follow any other', () => {
    for (const { name, stage, params, label } of draws()) {
      const rest = restFrame(stage, 0);
      expectSameFrame(sceneFrame(name, 0, stage, params), rest, `${label} t=0`);
      expectSameFrame(sceneFrame(name, 1, stage, params), rest, `${label} t=1`);
    }
  });

  test('every scene does something in between, and has a length', () => {
    for (const { name, stage, params, label } of draws()) {
      const rest = restFrame(stage, 0);
      const moved = [0.2, 0.35, 0.5, 0.65, 0.8].some((t) => {
        const frame = sceneFrame(name, t, stage, params);
        if (frame.length !== rest.length) return true;
        return frame.some((shape, i) => {
          const was = rest[i];
          if (shape.kind !== 'disc' || was?.kind !== 'disc') return true;
          return (
            Math.abs(shape.x - was.x) +
              Math.abs(shape.y - was.y) +
              Math.abs(shape.rx - was.rx) +
              Math.abs(shape.ry - was.ry) +
              shape.flash >
            0.5
          );
        });
      });
      expect(moved, label).toBe(true);
      const [least, most] = SCENES[name].seconds;
      expect(least).toBeGreaterThan(0);
      expect(most).toBeGreaterThanOrEqual(least);
    }
  });

  test('stays inside the canvas at every moment and width', () => {
    for (const { name, stage, params, label } of draws()) {
      for (let step = 0; step <= 100; step++) {
        const t = step / 100;
        for (const s of sceneFrame(name, t, stage, params)) {
          const at = `${label} t=${t}`;
          let reach: number;
          if (s.kind === 'disc') reach = Math.max(s.rx, s.ry);
          else if (s.kind === 'arc') reach = s.radius + s.width / 2;
          else reach = s.from + s.length;
          expect(s.x - reach, at).toBeGreaterThanOrEqual(-0.01);
          expect(s.x + reach, at).toBeLessThanOrEqual(stage.width + 0.01);
          expect(s.y - reach, at).toBeGreaterThanOrEqual(-0.01);
          expect(s.y + reach, at).toBeLessThanOrEqual(LINE_HEIGHT + 0.01);
          if (s.kind === 'disc') expect(s.flash, at).toBeGreaterThanOrEqual(0);
          if (s.kind === 'disc') expect(s.flash, at).toBeLessThanOrEqual(1);
        }
      }
    }
  });
});

describe('restFrame', () => {
  test('is the dot at home and the row at rest, at the start of a breath', () => {
    const stage = layoutStage(400);
    const frame = restFrame(stage, 0);
    expect(frame.length).toBe(stage.beads.length + 1);
    const hero = frame.at(-1);
    expect(hero?.kind === 'disc' && hero.role).toBe('hero');
    if (hero?.kind === 'disc') {
      expect(hero.x).toBe(stage.home.x);
      expect(hero.y).toBe(stage.home.y);
    }
  });
});

describe('createDirector', () => {
  const wide = layoutStage(900);

  test('never repeats a scene within its recent memory, and reaches them all', () => {
    const director = createDirector(seeded(42));
    const recent: SceneName[] = [];
    const seen = new Set<SceneName>();
    for (let i = 0; i < 1000; i++) {
      const cue = director.next(SET_PIECES_AFTER + i, wide);
      expect(recent.slice(-4)).not.toContain(cue.name);
      recent.push(cue.name);
      seen.add(cue.name);
    }
    expect(seen.size).toBe(SCENE_NAMES.length);
  });

  test('holds the set pieces back until the wait has gone on a while', () => {
    const director = createDirector(seeded(7));
    for (let i = 0; i < 300; i++) {
      const cue = director.next((i / 300) * (SET_PIECES_AFTER - 0.01), wide);
      expect(SCENES[cue.name].tier).toBe('light');
    }
  });

  test('gives set pieces a real share once they are unlocked', () => {
    const director = createDirector(seeded(99));
    let set = 0;
    for (let i = 0; i < 1000; i++) {
      if (SCENES[director.next(60, wide).name].tier === 'set') set++;
    }
    expect(set).toBeGreaterThan(300);
    expect(set).toBeLessThan(700);
  });

  test('breathers are short, and seconds stay in the scene range', () => {
    const director = createDirector(seeded(3));
    for (let i = 0; i < 500; i++) {
      const cue = director.next(i, wide);
      expect(cue.rest).toBeGreaterThanOrEqual(0);
      expect(cue.rest).toBeLessThanOrEqual(BREATHER_SECONDS[1]);
      const [least, most] = SCENES[cue.name].seconds;
      expect(cue.seconds).toBeGreaterThanOrEqual(least);
      expect(cue.seconds).toBeLessThanOrEqual(most);
    }
  });

  test('a narrow stage only gets scenes it has the dots for', () => {
    for (const width of [40, 120, 160]) {
      const stage = layoutStage(width);
      const director = createDirector(seeded(width));
      for (let i = 0; i < 300; i++) {
        const cue = director.next(60, stage);
        expect(SCENES[cue.name].minBeads).toBeLessThanOrEqual(stage.beads.length);
      }
    }
  });
});
