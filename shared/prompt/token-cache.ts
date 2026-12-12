/**
 * A bounded memo around a token counter.
 *
 * This is what makes running a real BPE tokenizer on the main thread reasonable. The
 * Prompt Manager re-assembles the whole prompt whenever anything changes, but the message
 * texts themselves almost never change between assemblies — so with a memo the cost of a
 * re-count is proportional to the new text rather than to the whole context window.
 *
 * Measured with gpt-tokenizer: a 40,000-token string counts in ~9ms cold. Warm, an
 * assembly that added one message costs the tokens of that one message.
 */

import type { ApiMessage } from '../types/chat.ts';

/** Text is used by World Info; complete messages are used for provider-context budgets. */
export interface TokenCounter {
  countText(text: string): number;
  /**
   * A whole chat: the reply priming (`countChat([])`) plus each message's own cost, so a
   * chat costs exactly the sum of its parts. Prompt budgets price messages one at a time
   * on that promise, and `memoizeCounter` builds whole-chat counts from it.
   */
  countChat(messages: readonly ApiMessage[]): number;
}

/** Most distinct keys retained. Characters are the real bound; this only caps entries. */
const DEFAULT_ENTRIES = 8192;

/**
 * Most key characters retained, about twice the message text of a full one-million-token
 * prompt. One assembly's messages have to fit with room to spare, or every assembly
 * would evict the messages the next one asks for.
 */
const DEFAULT_CHARS = 8_000_000;

export interface CounterCacheLimits {
  entries?: number;
  chars?: number;
}

/** Per-message costing with the whole-chat reply priming separated out. */
export interface MessageCoster {
  /** One message's tokens, excluding the priming every whole-chat count carries. */
  cost(message: ApiMessage): number;
  /** The priming itself, charged once against the assembled payload. */
  readonly replyPriming: number;
}

/**
 * Cost individual messages against a counter that prices whole chats.
 *
 * gpt-tokenizer includes completion priming in every `countChat`, so assigning a message to
 * a prompt slot has to subtract it and the final payload has to charge it once. Shared
 * rather than restated by each prompt builder: both `assemblePrompt` and the Co-Creator's
 * `buildDesignPrompt` need the identical accounting, and a divergence between them would
 * show up only as budgets that quietly disagree.
 */
export function messageCoster(counter: TokenCounter): MessageCoster {
  const replyPriming = counter.countChat([]);
  return {
    replyPriming,
    cost: (message) => counter.countChat([message]) - replyPriming,
  };
}

/**
 * Wrap a counter in a least-recently-used cache of texts and single messages.
 *
 * A whole chat is never a key. Its count is the priming plus each message's cached cost,
 * so a prompt that gained one message tokenizes only that message, and the cache holds
 * each message's text once rather than once per prompt it appeared in — a long chat's
 * serialised prompts, almost none of which recur, used to fill it a whole context at a
 * time.
 *
 * Bounded by entries and by the characters of the keys it holds. A single key over a
 * quarter of the character budget is counted but not kept: those are one-off requests
 * (a recap's or summary's whole transcript as one message) that would otherwise push out
 * the chat's messages for an answer nobody asks for again.
 */
export function memoizeCounter(
  counter: TokenCounter,
  limits: CounterCacheLimits = {},
): TokenCounter {
  const maxEntries = limits.entries ?? DEFAULT_ENTRIES;
  const maxChars = limits.chars ?? DEFAULT_CHARS;
  const maxKeyChars = maxChars / 4;
  // Map iterates in insertion order, so the first key is always the least recent.
  const cache = new Map<string, number>();
  let chars = 0;

  function cached(key: string, count: () => number): number {
    const hit = cache.get(key);
    if (hit !== undefined) {
      // Re-insert to mark it as most recently used.
      cache.delete(key);
      cache.set(key, hit);
      return hit;
    }

    const result = count();
    if (key.length > maxKeyChars) return result;
    cache.set(key, result);
    chars += key.length;
    // Never reaches the key just added: it is at most a quarter of the character budget.
    while (cache.size > maxEntries || chars > maxChars) {
      const oldest = cache.keys().next();
      if (oldest.done) break;
      cache.delete(oldest.value);
      chars -= oldest.value.length;
    }
    return result;
  }

  const countText = (text: string) =>
    text ? cached(`text:${text}`, () => counter.countText(text)) : 0;

  // Not a plain `return 0`: a whole-chat count of nothing is the reply priming the counter
  // charges on every call, and `messageCoster` subtracts exactly that.
  const priming = () => cached('chat:[]', () => counter.countChat([]));

  const countMessage = (message: ApiMessage) =>
    cached(`msg:${message.role}:${message.name ?? ''}:${message.content}`, () =>
      counter.countChat([message]),
    );

  return {
    countText,
    countChat: (messages) => {
      if (messages.length === 0) return priming();
      if (messages.length === 1) return countMessage(messages[0]!);
      const replyPriming = priming();
      let total = replyPriming;
      for (const message of messages) total += countMessage(message) - replyPriming;
      return total;
    },
  };
}
