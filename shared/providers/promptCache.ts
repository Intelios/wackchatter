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
 *
 * That last read is the one thing the end mark buys, so a chat marks its end only when a
 * resend is likely (`marksPromptEnd`): a user who never swipes would otherwise pay the write
 * premium on the changing tail of every turn for nothing.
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

/**
 * Undo `withCachePoints` on messages read back as data (a saved request body): a single
 * marked text part becomes its plain string again. Marks are wire framing, not prompt text,
 * so two prompts that differ only by them say the same thing. Anything else is left as it is.
 */
export function withoutCachePoints(messages: readonly unknown[]): unknown[] {
  return messages.map((message) => {
    if (!message || typeof message !== 'object') return message;
    const content = (message as { content?: unknown }).content;
    if (!Array.isArray(content) || content.length !== 1) return message;
    const part = content[0] as Partial<CachedTextPart> | null;
    if (
      part?.type !== 'text' ||
      typeof part.text !== 'string' ||
      !part.cache_control ||
      Object.keys(part).length !== 3
    ) {
      return message;
    }
    return { ...message, content: part.text };
  });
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
 *  3. with `end`, the end of the prompt, so a swipe or regenerate — the identical request
 *     again — reads the whole thing. Nothing else ever reads it: next turn the prompt
 *     differs right after mark 2. Without `end` the tail after mark 2 is ordinary input.
 *
 * When nothing is injected after the transcript, mark 2 is the end and is always there. A
 * prompt with no transcript is all fixed content and gets the one mark at its end.
 */
export function chatCachePoints(
  origins: readonly (readonly string[])[],
  options: { end: boolean },
): number[] {
  if (!origins.length) return [];
  const first = origins.findIndex(isTranscript);
  if (first === -1) return [origins.length - 1];
  let stable = first;
  while (isTranscript(origins[stable + 1])) stable += 1;
  return [
    ...new Set([
      ...(first > 0 ? [first - 1] : []),
      stable,
      ...(options.end ? [origins.length - 1] : []),
    ]),
  ];
}

/** What a reply records about how often it was asked for: one generation id per request. */
export interface ReplyAttempts {
  is_user: boolean;
  swipe_info?: readonly { extra?: { generation_id?: string } }[];
}

/** How many of a chat's latest replies its swipe habit is read from. */
export const REROLL_WINDOW = 10;

/**
 * The share of replies that must have been asked for again before a new turn marks its end.
 *
 * Marking the end writes the tail after the history mark at 1.25× the input price instead
 * of paying 1× for it. A resend marks its end whatever the history says, so the choice for a
 * new turn is between paying that premium now, or leaving the write to the first resend,
 * which then pays 1.25× where it would have read at 0.1×. Marking now wins when
 * P(resent) × (1.25 − 0.1) > 0.25 — about one reply in five. The tail's size scales both
 * sides alike, so it never moves the line. 0.1× is the dearest read any Claude charges;
 * cheaper reads lower the line only a little (0.2 at 0.025×).
 */
export const PROMPT_END_BREAK_EVEN = (1.25 - 1) / (1.25 - 0.1);

/**
 * The share of a chat's latest replies that were asked for more than once, read off the
 * generation ids their swipes record — a request's alternates carry none, so `n > 1` is not
 * mistaken for swiping. Replies with no id (greetings, imports, older libraries) say nothing
 * and are skipped; null when no reply says anything. A regenerate replaces its reply and
 * leaves no trace, so this counts swipes; the regenerate itself still marks its end.
 */
export function rerollShare(messages: readonly ReplyAttempts[]): number | null {
  let replies = 0;
  let rerolled = 0;
  for (let index = messages.length - 1; index >= 0 && replies < REROLL_WINDOW; index -= 1) {
    const message = messages[index]!;
    if (message.is_user) continue;
    const requests = new Set(
      (message.swipe_info ?? []).flatMap((info) => {
        const id = info.extra?.generation_id;
        return id ? [id] : [];
      }),
    );
    if (!requests.size) continue;
    replies += 1;
    if (requests.size > 1) rerolled += 1;
  }
  return replies ? rerolled / replies : null;
}

/**
 * What a chat request is to the end mark: a new `turn`, whose reply may be asked for again;
 * a `resend` of a prompt already sent (a swipe, regenerate or Rerun); or a request `once`,
 * whose prompt nothing sends again (continue, impersonate).
 */
export type PromptEndKind = 'turn' | 'resend' | 'once';

/**
 * Whether a chat request marks the end of its prompt. A resend always does: another may
 * follow, and when the first request marked its end this mark is a read, not a write. A new
 * turn does only when the chat's own history says its reply is likely to be asked for again,
 * so a chat with no history to go by starts unmarked.
 */
export function marksPromptEnd(kind: PromptEndKind, messages: readonly ReplyAttempts[]): boolean {
  if (kind !== 'turn') return kind === 'resend';
  return (rerollShare(messages) ?? 0) > PROMPT_END_BREAK_EVEN;
}
