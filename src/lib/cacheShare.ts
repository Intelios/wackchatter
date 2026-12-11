/**
 * How much of a conversation's prompts came out of the provider's cache: the readout the
 * chat's model pane and both Co-Creators' context rings show. Pure, so the rules are tested
 * here; only ever the provider's own counts, never an estimate.
 */

import { currentInfo, type MessageState } from '@shared/chat/message.ts';
import type { MessageExtra } from '@shared/types/chat.ts';

/** One reply's prompt, and how many of its tokens were read from the cache. */
export interface CacheReading {
  prompt: number;
  cached: number;
}

export interface CacheShare {
  /** The latest reply that reported its cache use. */
  last: CacheReading;
  /** Every reading in the window, summed. */
  overall: CacheReading;
  /** How many replies `overall` covers. */
  replies: number;
}

/** A whole percentage, never above 100: a provider's counts are not to be trusted blindly. */
export function percentCached(reading: CacheReading): number {
  if (reading.prompt <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((reading.cached / reading.prompt) * 100)));
}

/**
 * The latest reading and the total over the newest `window` of them, or null when no reply
 * reported its cache use. A provider that never reports it (Google's compatibility layer,
 * most custom endpoints) gives null, not a misleading 0%.
 */
export function cacheShare(
  readings: readonly CacheReading[],
  window = Number.POSITIVE_INFINITY,
): CacheShare | null {
  const last = readings.at(-1);
  if (!last) return null;
  const counted = Number.isFinite(window) ? readings.slice(-Math.max(1, window)) : readings;
  const overall = counted.reduce(
    (sum, reading) => ({
      prompt: sum.prompt + reading.prompt,
      cached: sum.cached + reading.cached,
    }),
    { prompt: 0, cached: 0 },
  );
  return { last, overall, replies: counted.length };
}

/**
 * A reply's reading, when its provider reported both the prompt and its cache use. Chat
 * replies from before `cached_tokens` was kept still carry a nonzero count in their trace;
 * a zero there was never written, so such a reply is unknown rather than a miss.
 */
export function readingFromExtra(extra: MessageExtra | undefined): CacheReading | null {
  const prompt = extra?.prompt_tokens;
  if (typeof prompt !== 'number' || prompt <= 0) return null;
  const cached = extra?.cached_tokens ?? extra?.trace?.cachedTokens;
  if (typeof cached !== 'number' || cached < 0) return null;
  return { prompt, cached };
}

/** A Preset Co-Creator reply's reading, from the usage its session records for pricing. */
export function readingFromUsage(
  usage: { inputTokens: number; cacheReadTokens?: number } | undefined,
): CacheReading | null {
  if (!usage || usage.inputTokens <= 0 || typeof usage.cacheReadTokens !== 'number') return null;
  return { prompt: usage.inputTokens, cached: Math.max(0, usage.cacheReadTokens) };
}

/** The readings of a transcript's replies, oldest first, each on its selected swipe. */
export function readingsFromMessages(messages: readonly MessageState[]): CacheReading[] {
  const readings: CacheReading[] = [];
  for (const message of messages) {
    if (message.is_user) continue;
    const reading = readingFromExtra(currentInfo(message).extra);
    if (reading) readings.push(reading);
  }
  return readings;
}

const tokens = (value: number) => value.toLocaleString('en-US');

/**
 * What the readout says. `value` is the short line; `title` gives the counts behind it.
 * `overallLabel` names the window ("session", "last 10"), shown only once there are two
 * replies to sum, since with one it would only repeat the last.
 */
export function describeCacheShare(
  share: CacheShare | null,
  overallLabel: string,
): { value: string; title: string } {
  if (!share) {
    return {
      value: 'Not reported yet',
      title: "Shown once a reply's provider reports how much of the prompt it read from its cache.",
    };
  }
  const last = `Last reply: ${tokens(share.last.cached)} of ${tokens(share.last.prompt)} prompt tokens read from cache.`;
  if (share.replies < 2) return { value: `Last reply ${percentCached(share.last)}%`, title: last };
  return {
    value: `Last reply ${percentCached(share.last)}% · ${overallLabel} ${percentCached(share.overall)}%`,
    title: `${last}\n${overallLabel[0]!.toUpperCase()}${overallLabel.slice(1)}: ${tokens(share.overall.cached)} of ${tokens(share.overall.prompt)} over ${share.replies} replies.`,
  };
}
