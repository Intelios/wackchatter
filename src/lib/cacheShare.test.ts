import { describe, expect, test } from 'bun:test';
import type { MessageState } from '@shared/chat/message.ts';
import type { MessageExtra } from '@shared/types/chat.ts';
import {
  cacheShare,
  describeCacheShare,
  percentCached,
  readingFromExtra,
  readingFromUsage,
  readingsFromMessages,
} from './cacheShare.ts';

function reply(extras: (MessageExtra | undefined)[], selected = extras.length - 1): MessageState {
  return {
    id: crypto.randomUUID(),
    name: 'Rosie',
    is_user: false,
    is_system: false,
    swipes: extras.map((_, i) => `swipe ${i}`),
    swipe_id: selected,
    swipe_info: extras.map((extra) => ({ send_date: '', ...(extra ? { extra } : {}) })),
  };
}

describe('a reply’s reading', () => {
  test('needs the provider’s prompt count and its cache count, zero included', () => {
    expect(readingFromExtra({ prompt_tokens: 1000, cached_tokens: 800 })).toEqual({
      prompt: 1000,
      cached: 800,
    });
    expect(readingFromExtra({ prompt_tokens: 1000, cached_tokens: 0 })).toEqual({
      prompt: 1000,
      cached: 0,
    });
    // A provider that said nothing about caching is unknown, never a 0% miss.
    expect(readingFromExtra({ prompt_tokens: 1000 })).toBeNull();
    expect(readingFromExtra({ cached_tokens: 10 })).toBeNull();
    expect(readingFromExtra(undefined)).toBeNull();
  });

  test('an older chat reply falls back to the count its trace kept', () => {
    const trace = { sent: 0, end: 10, outcome: 'finished' as const, cachedTokens: 640 };
    expect(readingFromExtra({ prompt_tokens: 800, trace })).toEqual({ prompt: 800, cached: 640 });
  });

  test('a Preset Co-Creator reply reads its recorded usage', () => {
    expect(readingFromUsage({ inputTokens: 5000, cacheReadTokens: 4000 })).toEqual({
      prompt: 5000,
      cached: 4000,
    });
    expect(readingFromUsage({ inputTokens: 5000 })).toBeNull();
    expect(readingFromUsage(undefined)).toBeNull();
  });

  test('only replies count, each on the swipe being shown', () => {
    const user: MessageState = { ...reply([undefined]), is_user: true };
    const swiped = reply(
      [
        { prompt_tokens: 100, cached_tokens: 0 },
        { prompt_tokens: 100, cached_tokens: 90 },
      ],
      0,
    );
    const silent = reply([{ prompt_tokens: 100 }]);
    expect(readingsFromMessages([user, swiped, silent])).toEqual([{ prompt: 100, cached: 0 }]);
  });
});

describe('the share', () => {
  const readings = [
    { prompt: 1000, cached: 0 },
    { prompt: 1000, cached: 500 },
    { prompt: 1000, cached: 900 },
  ];

  test('is the last reply and the sum over the window', () => {
    expect(cacheShare(readings)).toEqual({
      last: { prompt: 1000, cached: 900 },
      overall: { prompt: 3000, cached: 1400 },
      replies: 3,
    });
    expect(cacheShare(readings, 2)?.overall).toEqual({ prompt: 2000, cached: 1400 });
    expect(cacheShare([])).toBeNull();
  });

  test('is a whole percentage that a provider’s odd counts cannot push past 100', () => {
    expect(percentCached({ prompt: 3000, cached: 1400 })).toBe(47);
    expect(percentCached({ prompt: 100, cached: 150 })).toBe(100);
    expect(percentCached({ prompt: 0, cached: 0 })).toBe(0);
  });

  test('reads as one short line with the counts behind it', () => {
    expect(describeCacheShare(cacheShare(readings), 'session')).toEqual({
      value: 'Last reply 90% · session 47%',
      title:
        'Last reply: 900 of 1,000 prompt tokens read from cache.\nSession: 1,400 of 3,000 over 3 replies.',
    });
    // With one reply the sum would only repeat it.
    expect(describeCacheShare(cacheShare(readings.slice(0, 1)), 'session').value).toBe(
      'Last reply 0%',
    );
    expect(describeCacheShare(null, 'session').value).toBe('Not reported yet');
  });
});
