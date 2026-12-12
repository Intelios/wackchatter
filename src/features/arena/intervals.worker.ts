/**
 * The leaderboard's bootstrap, off the main thread. See `useRatingIntervals`.
 *
 * Nothing here but the call: the intervals come from the same pure `ratingIntervals` the
 * tests pin, so a worker answer and a main-thread one cannot differ.
 */

import { type IntervalRound, ratingIntervals } from './intervals.ts';

self.onmessage = (event: MessageEvent<{ id: number; rounds: IntervalRound[] }>) => {
  const { id, rounds } = event.data;
  // A list rather than the Map, in the Map's own order, which the receiver rebuilds.
  self.postMessage({ id, intervals: [...ratingIntervals(rounds).values()] });
};
