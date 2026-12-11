import { describe, expect, test } from 'bun:test';
import {
  cacheControl,
  chatCachePoints,
  MAX_CACHE_POINTS,
  usesExplicitCaching,
  withCachePoints,
} from './promptCache.ts';

describe('who marks the cache', () => {
  test('Claude through OpenRouter, and nothing else', () => {
    expect(
      usesExplicitCaching({ provider: 'openrouter', model: 'anthropic/claude-sonnet-5.5' }),
    ).toBe(true);
    expect(usesExplicitCaching({ provider: 'openrouter', model: 'google/gemini-4-argon' })).toBe(
      false,
    );
    // A custom endpoint may reject content parts; it never sees a mark.
    expect(usesExplicitCaching({ provider: 'custom', model: 'anthropic/claude-sonnet-5.5' })).toBe(
      false,
    );
  });

  test('five minutes travels without a ttl; an hour names it', () => {
    expect(cacheControl('5m')).toEqual({ type: 'ephemeral' });
    expect(cacheControl('1h')).toEqual({ type: 'ephemeral', ttl: '1h' });
  });
});

describe('marking messages', () => {
  const messages = [
    { role: 'system', content: 'rules' },
    { role: 'user', content: 'hi' },
    { role: 'assistant', content: '' },
    { role: 'assistant', content: null as string | null },
    { role: 'user', content: 'again' },
  ];

  test('marked content becomes one text part; everything else is untouched', () => {
    const marked = withCachePoints(messages, [0, 4], '5m');
    expect(marked[0]).toEqual({
      role: 'system',
      content: [{ type: 'text', text: 'rules', cache_control: { type: 'ephemeral' } }],
    });
    expect(marked[4]!.content).toEqual([
      { type: 'text', text: 'again', cache_control: { type: 'ephemeral' } },
    ]);
    expect(marked.slice(1, 4)).toEqual(messages.slice(1, 4));
    // The input is never mutated: assembly and the inspector keep plain strings.
    expect(messages[0]!.content).toBe('rules');
  });

  test('empty, missing and out-of-range points are skipped, duplicates count once', () => {
    const marked = withCachePoints(messages, [2, 3, 9, -1, 1, 1], '1h');
    expect(marked.filter((m) => Array.isArray(m.content))).toHaveLength(1);
    expect(marked[1]!.content).toEqual([
      { type: 'text', text: 'hi', cache_control: { type: 'ephemeral', ttl: '1h' } },
    ]);
  });

  test('never more than the provider allows; the latest marks win', () => {
    const many = Array.from({ length: 8 }, (_, i) => ({ role: 'user', content: `m${i}` }));
    const marked = withCachePoints(many, [0, 1, 2, 3, 4, 5, 6, 7], '5m');
    const indices = marked.flatMap((m, i) => (Array.isArray(m.content) ? [i] : []));
    expect(indices).toEqual([4, 5, 6, 7]);
    expect(indices).toHaveLength(MAX_CACHE_POINTS);
  });
});

describe('where an assembled chat stays the same next turn', () => {
  const H = ['chatHistory'];

  test('end of the fixed part, the last message before the first injection, and the end', () => {
    const origins = [
      ['main'],
      ['charDescription'],
      H,
      H,
      H,
      H,
      ['authorsNote'],
      H,
      H,
      ['jailbreak'],
    ];
    expect(chatCachePoints(origins)).toEqual([1, 5, 9]);
  });

  test('with nothing injected, the history mark is the end of the prompt', () => {
    expect(chatCachePoints([['main'], H, H, H])).toEqual([0, 3]);
  });

  test('a squashed or grouped message is not transcript, even when it carries history', () => {
    expect(chatCachePoints([['main'], H, H, ['chatHistory', 'worldInfoDepth'], H])).toEqual([
      0, 2, 4,
    ]);
  });

  test('a prompt with no transcript is marked once, at its end', () => {
    expect(chatCachePoints([['main'], ['charDescription']])).toEqual([1]);
    expect(chatCachePoints([])).toEqual([]);
  });

  test('a transcript at the very start has no fixed part to mark', () => {
    expect(chatCachePoints([H, H, ['jailbreak']])).toEqual([1, 2]);
  });
});
