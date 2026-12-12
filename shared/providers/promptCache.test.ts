import { describe, expect, test } from 'bun:test';
import {
  cacheControl,
  chatCachePoints,
  MAX_CACHE_POINTS,
  marksPromptEnd,
  PROMPT_END_BREAK_EVEN,
  REROLL_WINDOW,
  rerollShare,
  usesExplicitCaching,
  withCachePoints,
  withoutCachePoints,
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

  test('reading a marked body back gives the plain messages again', () => {
    for (const lifetime of ['5m', '1h'] as const) {
      expect(withoutCachePoints(withCachePoints(messages, [0, 1, 4], lifetime))).toEqual(messages);
    }
  });

  test('only a single marked text part is unwrapped', () => {
    const other = [
      { role: 'user', content: [{ type: 'text', text: 'no mark' }] },
      {
        role: 'user',
        content: [
          { type: 'text', text: 'a', cache_control: { type: 'ephemeral' } },
          { type: 'text', text: 'b' },
        ],
      },
      {
        role: 'user',
        content: [{ type: 'image_url', image_url: 'x', cache_control: { type: 'ephemeral' } }],
      },
      'not a message',
      null,
    ];
    expect(withoutCachePoints(other)).toEqual(other);
  });
});

describe('where an assembled chat stays the same next turn', () => {
  const H = ['chatHistory'];
  const injected = [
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

  test('end of the fixed part, the last message before the first injection, and the end', () => {
    expect(chatCachePoints(injected, { end: true })).toEqual([1, 5, 9]);
  });

  test('without the end mark the changing tail is ordinary input; the stable marks stay', () => {
    expect(chatCachePoints(injected, { end: false })).toEqual([1, 5]);
  });

  test('with nothing injected, the history mark is the end of the prompt', () => {
    expect(chatCachePoints([['main'], H, H, H], { end: true })).toEqual([0, 3]);
    expect(chatCachePoints([['main'], H, H, H], { end: false })).toEqual([0, 3]);
  });

  test('a squashed or grouped message is not transcript, even when it carries history', () => {
    const origins = [['main'], H, H, ['chatHistory', 'worldInfoDepth'], H];
    expect(chatCachePoints(origins, { end: true })).toEqual([0, 2, 4]);
    expect(chatCachePoints(origins, { end: false })).toEqual([0, 2]);
  });

  test('a prompt with no transcript is marked once, at its end', () => {
    for (const end of [true, false]) {
      expect(chatCachePoints([['main'], ['charDescription']], { end })).toEqual([1]);
      expect(chatCachePoints([], { end })).toEqual([]);
    }
  });

  test('a transcript at the very start has no fixed part to mark', () => {
    expect(chatCachePoints([H, H, ['jailbreak']], { end: true })).toEqual([1, 2]);
    expect(chatCachePoints([H, H, ['jailbreak']], { end: false })).toEqual([1]);
  });
});

describe('when the end of a chat prompt is worth marking', () => {
  const user = { is_user: true };
  /** A reply made by one request per id; `null` is an alternate or a swipe with no id. */
  const reply = (...ids: (string | null)[]) => ({
    is_user: false,
    swipe_info: ids.map((id) => (id ? { extra: { generation_id: id } } : {})),
  });
  let next = 0;
  const once = () => reply(`g${next++}`);
  const twice = () => reply(`g${next++}`, `g${next++}`);

  test('the line is where marking now costs the same as leaving the write to a resend', () => {
    const share = PROMPT_END_BREAK_EVEN;
    // Mark now: write the tail at 1.25×, a resend reads it at 0.1×. Leave it: pay 1×, and a
    // resend writes it at 1.25×.
    expect(1.25 + share * 0.1).toBeCloseTo(1 + share * 1.25, 10);
    expect(share).toBeGreaterThan(0.2);
    expect(share).toBeLessThan(0.25);
  });

  test('a reply counts as rerolled when more than one request made it', () => {
    expect(rerollShare([user, once(), user, twice(), user, once(), user, once()])).toBe(0.25);
  });

  test('alternates from one request are not a reroll', () => {
    // `n > 1`: one request, its alternates carrying no id of their own.
    expect(rerollShare([user, reply('a', null, null), user, reply('b', null)])).toBe(0);
  });

  test('replies with no generation id say nothing; with none at all there is no share', () => {
    // A greeting with alternate greetings, an imported reply: swipes, but no requests.
    const greeting = reply(null, null, null);
    expect(rerollShare([greeting])).toBeNull();
    expect(rerollShare([])).toBeNull();
    expect(rerollShare([greeting, user, twice()])).toBe(1);
    // The placeholder being generated has no id yet and changes nothing.
    expect(rerollShare([greeting, user, twice(), user, reply(null)])).toBe(1);
  });

  test('only the latest replies count', () => {
    const old = Array.from({ length: 20 }, () => [user, twice()]).flat();
    const recent = Array.from({ length: REROLL_WINDOW }, () => [user, once()]).flat();
    expect(rerollShare([...old, ...recent])).toBe(0);
    expect(rerollShare([...recent, ...old])).toBe(1);
  });

  test('a resend always marks its end, and a request nothing resends never does', () => {
    expect(marksPromptEnd('resend', [])).toBe(true);
    expect(marksPromptEnd('once', [user, twice(), user, twice()])).toBe(false);
  });

  test('a new turn marks its end only when the chat rerolls often enough to pay for it', () => {
    expect(marksPromptEnd('turn', [])).toBe(false);
    const turns = (rerolled: number) => [
      ...Array.from({ length: REROLL_WINDOW - rerolled }, () => [user, once()]).flat(),
      ...Array.from({ length: rerolled }, () => [user, twice()]).flat(),
    ];
    expect(marksPromptEnd('turn', turns(0))).toBe(false);
    expect(marksPromptEnd('turn', turns(2))).toBe(false);
    expect(marksPromptEnd('turn', turns(3))).toBe(true);
    expect(marksPromptEnd('turn', turns(REROLL_WINDOW))).toBe(true);
  });
});
