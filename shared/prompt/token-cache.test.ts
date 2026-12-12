import { describe, expect, test } from 'bun:test';
import type { ApiMessage } from '../types/chat.ts';
import type { TokenCounter } from './token-cache.ts';
import { memoizeCounter } from './token-cache.ts';

/** A counter that records how often it was actually invoked. */
function tracking() {
  const calls: string[] = [];
  const counter: TokenCounter = {
    countText: (text) => {
      calls.push(text);
      return text.length;
    },
    countChat: (messages) => messages.length,
  };
  return { counter, calls };
}

describe('memoizeCounter', () => {
  test('a repeat lookup does not invoke the underlying counter', () => {
    const { counter, calls } = tracking();
    const memoized = memoizeCounter(counter);

    expect(memoized.countText('hello')).toBe(5);
    expect(memoized.countText('hello')).toBe(5);
    expect(memoized.countText('hello')).toBe(5);
    expect(calls).toEqual(['hello']);
  });

  test('distinct strings do not collide', () => {
    const memoized = memoizeCounter({ countText: (text) => text.length, countChat: () => 0 });
    expect(memoized.countText('ab')).toBe(2);
    expect(memoized.countText('abc')).toBe(3);
    expect(memoized.countText('')).toBe(0);
  });

  test('an empty string short-circuits without calling through', () => {
    const { counter, calls } = tracking();
    expect(memoizeCounter(counter).countText('')).toBe(0);
    expect(calls).toEqual([]);
  });

  test('the cache is bounded', () => {
    const { counter, calls } = tracking();
    const memoized = memoizeCounter(counter, { entries: 3 });

    for (const text of ['a', 'b', 'c', 'd']) memoized.countText(text);
    expect(calls.length).toBe(4);

    // 'a' was evicted when 'd' arrived, so it has to be recomputed.
    memoized.countText('a');
    expect(calls.length).toBe(5);

    // 'd' is still resident.
    memoized.countText('d');
    expect(calls.length).toBe(5);
  });

  test('a hit refreshes recency, so a hot entry is not evicted', () => {
    const { counter, calls } = tracking();
    const memoized = memoizeCounter(counter, { entries: 3 });

    memoized.countText('a');
    memoized.countText('b');
    memoized.countText('c');
    memoized.countText('a'); // 'a' becomes most recent; 'b' is now the oldest
    memoized.countText('d'); // evicts 'b'

    const before = calls.length;
    memoized.countText('a');
    expect(calls.length).toBe(before);

    memoized.countText('b');
    expect(calls.length).toBe(before + 1);
  });

  test('the memoized counter caches complete message shapes too', () => {
    const memoized = memoizeCounter({
      countText: (text) => text.trim().split(/\s+/).filter(Boolean).length,
      countChat: (messages) => messages.length,
    });
    const messages = [{ role: 'user' as const, content: 'one two three' }];
    expect(memoized.countChat(messages)).toBe(1);
    expect(memoized.countChat(messages)).toBe(1);
  });

  test('a key over a quarter of the character budget is counted but not kept', () => {
    const { counter, calls } = tracking();
    const memoized = memoizeCounter(counter, { chars: 40 });
    const huge = 'x'.repeat(20);

    memoized.countText(huge);
    memoized.countText(huge);
    expect(calls).toEqual([huge, huge]);
  });

  test('retained text is bounded by characters, oldest out first', () => {
    const { counter, calls } = tracking();
    // Each key is `text:` plus four letters, nine characters; four fit in 36.
    const memoized = memoizeCounter(counter, { chars: 36 });

    for (const text of ['aaaa', 'bbbb', 'cccc', 'dddd', 'eeee']) memoized.countText(text);
    memoized.countText('eeee');
    memoized.countText('bbbb');
    expect(calls.length).toBe(5);

    memoized.countText('aaaa');
    expect(calls.length).toBe(6);
  });
});

describe('memoizeCounter on whole chats', () => {
  /** Additive like the real counters: priming plus framing, role and content per message. */
  function envelope() {
    const seen: number[] = [];
    const counter: TokenCounter = {
      countText: (text) => text.length,
      countChat: (messages) => {
        seen.push(messages.length);
        return 3 + messages.reduce((n, m) => n + 3 + m.role.length + m.content.length, 0);
      },
    };
    return { counter, seen };
  }

  const chat: ApiMessage[] = [
    { role: 'system', content: 'You are Seraphina.' },
    { role: 'user', content: 'Hello there.' },
    { role: 'assistant', content: 'Well met.' },
  ];

  test('a whole chat costs what the counter would charge for it', () => {
    const { counter } = envelope();
    expect(memoizeCounter(counter).countChat(chat)).toBe(counter.countChat(chat));
  });

  test('a whole chat is counted message by message, never as one serialised prompt', () => {
    const { counter, seen } = envelope();
    memoizeCounter(counter).countChat(chat);
    expect(Math.max(...seen)).toBe(1);
  });

  test('a chat that gained a message counts only the new message', () => {
    const { counter, seen } = envelope();
    const memoized = memoizeCounter(counter);
    memoized.countChat(chat);
    seen.length = 0;

    const next = [...chat, { role: 'user' as const, content: 'Which way to the river?' }];
    expect(memoized.countChat(next)).toBe(counter.countChat(next));
    // The second entry is the reference count above, not the memo.
    expect(seen).toEqual([1, 4]);
  });
});
