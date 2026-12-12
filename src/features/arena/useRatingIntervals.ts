/**
 * The leaderboard's rating bands, computed in a worker.
 *
 * The bootstrap in `intervals.ts` replays the history 300 times, tens of milliseconds for a
 * few thousand rounds, and it reran every time the board mounted, a face was picked or a
 * round landed. Here it runs in `intervals.worker.ts`, and each answer is remembered under
 * its sample's content key, so coming back to the board or to a face already seen is
 * instant and only a history that really changed is recomputed.
 *
 * While a new answer is computing, the bands already on screen stay up, so a vote moves
 * them once instead of blanking them. Before the first answer the hook returns `null` and
 * the board draws no plot yet: its scale is read off the bands, so dots drawn without them
 * would jump when they arrived.
 *
 * If the worker cannot start or fails, everything from then on runs on the main thread,
 * slower but the same numbers.
 */

import type { ArenaRound } from '@shared/types/arena.ts';
import { useEffect, useMemo, useState } from 'react';
import {
  type IntervalRound,
  type IntervalSample,
  intervalSample,
  type RatingInterval,
  ratingIntervals,
} from './intervals.ts';

export type Intervals = ReadonlyMap<string, RatingInterval>;

const NONE: Intervals = new Map();

/** Answers kept: the whole board plus a handful of faces. */
const REMEMBERED = 8;

const answers = new Map<string, Intervals>();
const running = new Map<string, Promise<Intervals>>();

/** `undefined` before the first job, `null` once it has failed for good. */
let worker: Worker | null | undefined;
let nextId = 0;
const waiting = new Map<
  number,
  { rounds: IntervalRound[]; done: (list: RatingInterval[]) => void }
>();

function onMainThread(rounds: IntervalRound[]): RatingInterval[] {
  return [...ratingIntervals(rounds).values()];
}

function startWorker(): Worker | null {
  if (worker !== undefined) return worker;
  try {
    const started = new Worker(new URL('./intervals.worker.ts', import.meta.url), {
      type: 'module',
    });
    started.onmessage = (event: MessageEvent<{ id: number; intervals: RatingInterval[] }>) => {
      const job = waiting.get(event.data.id);
      if (!job) return;
      waiting.delete(event.data.id);
      job.done(event.data.intervals);
    };
    started.onerror = started.onmessageerror = () => {
      started.terminate();
      worker = null;
      for (const job of waiting.values()) job.done(onMainThread(job.rounds));
      waiting.clear();
    };
    worker = started;
  } catch {
    worker = null;
  }
  return worker;
}

function compute(rounds: IntervalRound[]): Promise<RatingInterval[]> {
  const target = startWorker();
  if (!target) return Promise.resolve(onMainThread(rounds));
  return new Promise((done) => {
    const id = ++nextId;
    waiting.set(id, { rounds, done });
    target.postMessage({ id, rounds });
  });
}

/** The remembered answer for this sample, if there is one. An empty history needs none. */
export function knownIntervals(sample: IntervalSample): Intervals | undefined {
  if (sample.rounds.length === 0) return NONE;
  return answers.get(sample.key);
}

/** The answer for this sample, from memory or the worker. One job per key at a time. */
export function requestIntervals(sample: IntervalSample): Promise<Intervals> {
  const known = knownIntervals(sample);
  if (known) return Promise.resolve(known);
  let job = running.get(sample.key);
  if (!job) {
    job = compute(sample.rounds).then((list) => {
      const answer: Intervals = new Map(list.map((entry) => [entry.contenderId, entry]));
      running.delete(sample.key);
      answers.set(sample.key, answer);
      if (answers.size > REMEMBERED) answers.delete(answers.keys().next().value as string);
      return answer;
    });
    running.set(sample.key, job);
  }
  return job;
}

/**
 * The bands for these rounds: this history's own once known, the previous ones while it
 * computes, `null` before any have arrived.
 */
export function useRatingIntervals(rounds: readonly ArenaRound[]): Intervals | null {
  const sample = useMemo(() => intervalSample(rounds), [rounds]);
  const [shown, setShown] = useState<Intervals | null>(() => knownIntervals(sample) ?? null);

  useEffect(() => {
    let live = true;
    void requestIntervals(sample).then((answer) => {
      if (live) setShown(answer);
    });
    return () => {
      live = false;
    };
  }, [sample]);

  return knownIntervals(sample) ?? shown;
}
