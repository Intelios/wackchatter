/**
 * Explicit prompt caching: where a request marks the provider's cache, and for how long.
 *
 * Claude caches only what a request marks. OpenRouter forwards `cache_control` on a content
 * part to Anthropic, so a marked message becomes a cache entry every later request with the
 * same prefix can read at a fraction of the input price. Everything else we talk to caches by
 * itself (or not at all) and must see plain string content, so marking is gated on the model.
 *
 * A mark is a write. An entry is read only by a later request whose prompt is byte-identical
 * up to that point, so a mark belongs where the prompt stays the same next time, never on
 * content that moves. Measured against OpenRouter → Claude Haiku 5.5 (Dec 2026):
 *  - no marks: nothing is ever cached;
 *  - one mark on the last message (OpenRouter's automatic mode): every chat turn rewrites the
 *    cache and reads none of it, because the Author's Note and post-history prompt at the end
 *    sit somewhere else next turn — dearer than not caching at all;
 *  - marks where the prompt is stable (below): turn two read 80% of its prompt, and a swipe,
 *    which resends the identical request, read all of it.
 */

import { isAnthropicModel } from './request.ts';

/** Anthropic honours at most this many marks per request and rejects more. */
export const MAX_CACHE_POINTS = 4;

/**
 * How long an entry lives without a read; each read restarts it. Five minutes suits the chat,
 * whose turns come close together. One hour suits the Co-Creators, where the user stops to
 * read and think: it costs twice the input price to write instead of 1.25×, but after the
 * first request a write only covers what is new, so the premium is small next to losing the
 * whole prefix to a ten-minute pause.
 */
export type CacheLifetime = '5m' | '1h';

export interface CacheControl {
  type: 'ephemeral';
  ttl?: '1h';
}

export interface CachedTextPart {
  type: 'text';
  text: string;
  cache_control: CacheControl;
}

/** A message whose string content may have become a single marked text part. */
export type CacheableMessage<T extends { content: unknown }> = Omit<T, 'content'> & {
  content: T['content'] | CachedTextPart[];
};

/** Whether requests to this model must mark their cache: Claude, through OpenRouter. */
export function usesExplicitCaching(model: { provider: string; model: string }): boolean {
  return model.provider === 'openrouter' && isAnthropicModel(model.model);
}

/** Five minutes is the provider's default and travels without a `ttl`. */
export function cacheControl(lifetime: CacheLifetime): CacheControl {
  return lifetime === '1h' ? { type: 'ephemeral', ttl: '1h' } : { type: 'ephemeral' };
}

/**
 * Mark the messages at `points`, turning their string content into one marked text part.
 *
 * Messages without string content (an assistant tool call with no text) or with empty text
 * cannot carry a mark and are skipped. Past `MAX_CACHE_POINTS` the latest marks win: a later
 * entry covers everything before it, so dropping an early one costs a fallback, never the
 * main read. Every mark in one request shares a lifetime — Anthropic requires longer-lived
 * entries to come first, and one lifetime can never break that.
 */
export function withCachePoints<T extends { content: unknown }>(
  messages: readonly T[],
  points: Iterable<number>,
  lifetime: CacheLifetime,
): CacheableMessage<T>[] {
  const marked = new Set(
    [...new Set(points)]
      .filter((index) => {
        const content = messages[index]?.content;
        return typeof content === 'string' && content.length > 0;
      })
      .sort((a, b) => a - b)
      .slice(-MAX_CACHE_POINTS),
  );
  const control = cacheControl(lifetime);
  return messages.map(
    (message, index): CacheableMessage<T> =>
      marked.has(index)
        ? {
            ...message,
            content: [
              { type: 'text', text: message.content as string, cache_control: { ...control } },
            ],
          }
        : message,
  );
}

/** A transcript message as `assemblePrompt` labels it, as opposed to anything it injected. */
function isTranscript(origin: readonly string[] | undefined): boolean {
  return origin?.length === 1 && origin[0] === 'chatHistory';
}

/**
 * Where an assembled chat prompt stays the same from one turn to the next, by the
 * assembler's `origins` (index for index with its messages):
 *
 *  1. the end of everything before the transcript — main prompt, card, examples — which
 *     survives even when the history window moves;
 *  2. the last transcript message before the first thing injected into or after it (Author's
 *     Note at depth, lore at depth, post-history instructions). Next turn the injections sit
 *     further on and everything up to here is unchanged, so this is the read that carries a
 *     long chat;
 *  3. the end of the prompt, so a swipe or regenerate — the identical request again — reads
 *     the whole thing.
 *
 * A prompt with no transcript is all fixed content and gets the one mark at its end.
 */
export function chatCachePoints(origins: readonly (readonly string[])[]): number[] {
  if (!origins.length) return [];
  const first = origins.findIndex(isTranscript);
  if (first === -1) return [origins.length - 1];
  let stable = first;
  while (isTranscript(origins[stable + 1])) stable += 1;
  return [...new Set([...(first > 0 ? [first - 1] : []), stable, origins.length - 1])];
}
