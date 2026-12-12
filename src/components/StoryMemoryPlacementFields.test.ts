import { describe, expect, test } from 'bun:test';
import { placementCacheNote } from './StoryMemoryPlacementFields.tsx';

describe('the placement cache note', () => {
  test('Nexus recall ahead of the chat says what it costs', () => {
    expect(placementCacheNote('memories', 'afterMain')).toContain('uncached');
    expect(placementCacheNote('memories', 'beforeMain')).toContain('uncached');
  });

  test('in chat, nowhere, and the rarely-changing summary get no note', () => {
    expect(placementCacheNote('memories', 'atDepth')).toBeUndefined();
    expect(placementCacheNote('memories', 'none')).toBeUndefined();
    expect(placementCacheNote('summary', 'afterMain')).toBeUndefined();
  });
});
