import { afterEach, describe, expect, expectTypeOf, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DEFAULT_SINGLE_COMPOSER_LAYOUT } from '../../shared/composer/layout.ts';
import {
  type ChatReasoningEffortPatch,
  type ChatReasoningEfforts,
  type CoCreatorReasoningEffortPatch,
  type CoCreatorReasoningEfforts,
  emptyCoCreatorReasoningEfforts,
} from '../../shared/models/reasoning.ts';
import type { ModelSlots } from '../../shared/models/slots.ts';
import type { Connection } from '../../shared/providers/types.ts';
import type {
  AppSettings,
  SettingsPatch,
  SpeakerPaletteOverride,
} from '../../shared/types/settings.ts';
import {
  DEFAULT_COCREATOR,
  DEFAULT_CONNECTION_ID,
  DEFAULT_DIALOGUE_COLORS,
  DEFAULT_GUIDANCE,
  DEFAULT_SETTINGS,
  DEFAULT_SUMMARY,
  LEGACY_SUMMARY_PROMPT,
  MAX_RECENT_PERSONAS,
} from '../../shared/types/settings.ts';
import { DEFAULT_WI_SETTINGS } from '../../shared/types/worldinfo.ts';
import { DEFAULT_DATA_DIR, PATHS, setDataDir } from './paths.ts';
import {
  applyConnectionPatch,
  deleteConnectionEntry,
  dropConnection,
  getSettings,
  mergeSettings,
  nextConnectionName,
  reassignArenaCardPool,
  reassignCharacterCrop,
  reassignCharacterDialogueColor,
  reassignCharacterExampleSets,
  reassignCharacterRating,
  reassignGlobalLorebooks,
  removePersonaDialogueColor,
  resetSettingsCache,
  sameEndpoint,
  saveSettings,
} from './settings.ts';

function connection(id: string, name: string, overrides?: Partial<Connection>): Connection {
  return {
    id,
    name,
    provider: 'custom',
    baseUrl: `http://${id}`,
    showReasoning: true,
    ...overrides,
  };
}

test('side-chat defaults merge field-wise', () => {
  const current = mergeSettings(base(), {
    coCreator: { sideChat: { outputTokens: 1024 } } as never,
  });
  const next = mergeSettings(current, {
    coCreator: { sideChat: { contextTokens: 32768 } } as never,
  });
  expect(next.coCreator.sideChat).toEqual({ outputTokens: 1024, contextTokens: 32768 });
  expect(next.coCreator.systemPrompt).toBe(current.coCreator.systemPrompt);
  expect(mergeSettings(next, { streamingFps: 20 }).coCreator.sideChat).toEqual(
    next.coCreator.sideChat,
  );
});

function base(): AppSettings {
  return structuredClone(DEFAULT_SETTINGS);
}

describe('mergeSettings', () => {
  test('the last backup time is the server’s to write, never a patch’s', () => {
    const current = { ...base(), lastBackupAt: '2026-11-07T10:00:00.000Z' };
    expect(mergeSettings(current, { lastBackupAt: '2020-01-01T00:00:00.000Z' }).lastBackupAt).toBe(
      '2026-11-07T10:00:00.000Z',
    );
    expect(mergeSettings(current, { lastBackupAt: null }).lastBackupAt).toBe(
      '2026-11-07T10:00:00.000Z',
    );
    expect(DEFAULT_SETTINGS.lastBackupAt).toBeNull();
  });

  test('collapsed chat-menu families round-trip and default to open', () => {
    // The collapsed set, not the expanded one: an empty default means a family added by a
    // later build arrives visible rather than pre-collapsed.
    expect(DEFAULT_SETTINGS.collapsedChatMenuGroups).toEqual([]);

    const next = mergeSettings(base(), { collapsedChatMenuGroups: ['inspect', 'reply'] });
    expect(next.collapsedChatMenuGroups).toEqual(['inspect', 'reply']);

    // An unrelated patch leaves the list alone rather than resetting it — the spread carries
    // it, exactly like collapsedCharacterFolders.
    expect(mergeSettings(next, { usageLog: true }).collapsedChatMenuGroups).toEqual([
      'inspect',
      'reply',
    ]);
  });

  test('a composer layout update keeps its arrangement', () => {
    const single = structuredClone(DEFAULT_SINGLE_COMPOSER_LAYOUT);
    single.rows[0]!.centre.push(single.rows[0]!.right.splice(0, 1)[0]!);
    const next = mergeSettings(base(), { composerLayouts: { single } });
    expect(next.composerLayouts.single).toEqual(single);
  });

  test('a malformed composer layout cannot wipe a saved layout', () => {
    const current = base();
    const next = mergeSettings(current, {
      composerLayouts: { single: { rows: [] } } as never,
    });
    expect(next.composerLayouts.single).toEqual(current.composerLayouts.single);
  });

  test('deleting a quick command removes its pinned composer shortcut', () => {
    const current = base();
    current.quickCommands = [
      { id: 'kept', name: 'Kept', text: 'a' },
      { id: 'gone', name: 'Gone', text: 'b' },
    ];
    current.composerLayouts.single.rows[0]!.centre = [
      { id: 'quick:kept', display: 'label' },
      { id: 'quick:gone', display: 'icon' },
    ];
    const next = mergeSettings(current, { quickCommands: [current.quickCommands[0]!] });
    expect(next.composerLayouts.single.rows[0]!.centre).toEqual([
      { id: 'quick:kept', display: 'label' },
    ]);
  });

  test('a partial worldInfo patch keeps every untouched field', () => {
    // The bug a shallow spread would cause: changing the scan depth in the UI silently
    // resets the budget, recursion and both match settings.
    const next = mergeSettings(base(), { worldInfo: { depth: 7 } as never });

    expect(next.worldInfo.depth).toBe(7);
    expect(next.worldInfo.budget).toBe(DEFAULT_WI_SETTINGS.budget);
    expect(next.worldInfo.recursive).toBe(DEFAULT_WI_SETTINGS.recursive);
    expect(next.worldInfo.matchWholeWords).toBe(DEFAULT_WI_SETTINGS.matchWholeWords);
  });

  test('false is a real value, not an absence', () => {
    const next = mergeSettings(base(), { worldInfo: { recursive: false } as never });
    expect(next.worldInfo.recursive).toBe(false);
  });

  test('zero is a real value, so a cap can be cleared', () => {
    const capped = mergeSettings(base(), { worldInfo: { budgetCap: 500 } as never });
    expect(
      mergeSettings(capped, { worldInfo: { budgetCap: 0 } as never }).worldInfo.budgetCap,
    ).toBe(0);
  });

  test('a wrong-typed field falls back to its default rather than poisoning the file', () => {
    const next = mergeSettings(base(), { worldInfo: { depth: 'lots' } as never });
    expect(next.worldInfo.depth).toBe(DEFAULT_WI_SETTINGS.depth);
  });

  test('omitting worldInfo leaves it untouched', () => {
    const current = mergeSettings(base(), { worldInfo: { depth: 9 } as never });
    expect(mergeSettings(current, { streamingFps: 15 }).worldInfo.depth).toBe(9);
  });

  test('a connections patch is ignored — the list mutates only per-connection', () => {
    // The wholesale array was how a stale tab (or a body like `{"connections": null}`)
    // could delete every connection, and the key pruning that follows a deletion made
    // that irreversible. Pinning the list is what the per-connection endpoints rely on.
    const current = base();
    for (const patch of [
      { connections: [] },
      { connections: null },
      { connections: [{ id: 'intruder', name: 'X' }] },
    ]) {
      const next = mergeSettings(current, patch as never);
      expect(next.connections).toEqual(current.connections);
    }
  });

  test('model slots merge field-wise: picking one never resets another', () => {
    const chat = { connectionId: DEFAULT_CONNECTION_ID, modelId: 'chat-model' };
    const nexus = { connectionId: DEFAULT_CONNECTION_ID, modelId: 'memory-model' };
    const first = mergeSettings(base(), { models: { chat } });
    const second = mergeSettings(first, { models: { nexus } });
    expect(second.models.chat).toEqual(chat);
    expect(second.models.nexus).toEqual(nexus);
    expect(mergeSettings(second, { models: { chat: null } }).models.nexus).toEqual(nexus);
  });

  test('a slot naming no saved connection is cleared', () => {
    const next = mergeSettings(base(), {
      models: { chat: { connectionId: 'missing', modelId: 'm' } },
    });
    expect(next.models.chat).toBeNull();
  });

  test('recent models are capped and deduped on the way in', () => {
    const ref = (n: number) => ({ connectionId: DEFAULT_CONNECTION_ID, modelId: `m${n}` });
    const next = mergeSettings(base(), {
      recentModels: [ref(1), ref(1), ...Array.from({ length: 20 }, (_, i) => ref(i + 2))],
    });
    expect(next.recentModels).toHaveLength(8);
    expect(next.recentModels.slice(0, 2)).toEqual([ref(1), ref(2)]);
    expect(mergeSettings(next, { recentModels: null as never }).recentModels).toEqual(
      next.recentModels,
    );
  });

  test('favourites are deduped and kept; picker groups keep booleans only', () => {
    const ref = (n: number) => ({ connectionId: DEFAULT_CONNECTION_ID, modelId: `m${n}` });
    const next = mergeSettings(base(), {
      favoriteModels: [ref(1), ref(2), ref(1), { connectionId: 'missing', modelId: 'x' }],
      modelPickerGroups: { 'conn:default': false, junk: 'no' as never },
    });
    expect(next.favoriteModels).toEqual([ref(1), ref(2)]);
    expect(next.modelPickerGroups).toEqual({ 'conn:default': false });
    const untouched = mergeSettings(next, { streamingFps: 60 });
    expect(untouched.favoriteModels).toEqual(next.favoriteModels);
    expect(untouched.modelPickerGroups).toEqual(next.modelPickerGroups);
  });

  test('the settings revision is the server’s write counter, never a patch’s', () => {
    const current = { ...base(), settingsRevision: 41 };
    expect(mergeSettings(current, { settingsRevision: 9000 }).settingsRevision).toBe(41);
    expect(
      mergeSettings(current, { settingsRevision: -1, streamingFps: 10 }).settingsRevision,
    ).toBe(41);
  });

  test('unknown keys survive, so a newer build cannot be downgraded into data loss', () => {
    const current = { ...base(), futureKey: 'kept' };
    expect(mergeSettings(current, { streamingFps: 60 }).futureKey).toBe('kept');
  });

  test('personaId can be set and cleared', () => {
    const set = mergeSettings(base(), { personaId: 'abc' });
    expect(set.personaId).toBe('abc');
    expect(mergeSettings(set, { personaId: null }).personaId).toBeNull();
  });

  test('global variables replace atomically and discard unsupported values', () => {
    const current = mergeSettings(base(), { variables: { kept: 1, removed: 'old' } });
    const next = mergeSettings(current, {
      variables: { text: 'yes', number: 3, bad: { nested: true } } as never,
    });

    expect(next.variables).toEqual({ text: 'yes', number: 3 });
  });

  test('an empty global-variable map clears all globals', () => {
    const current = mergeSettings(base(), { variables: { score: 10 } });
    expect(mergeSettings(current, { variables: {} }).variables).toEqual({});
  });

  test('a partial guidance patch keeps every untouched field', () => {
    const next = mergeSettings(base(), { guidance: { template: 'Do: {{input}}' } as never });

    expect(next.guidance.template).toBe('Do: {{input}}');
    expect(next.guidance.role).toBe(DEFAULT_GUIDANCE.role);
    expect(next.guidance.guideDepth).toBe(DEFAULT_GUIDANCE.guideDepth);
    expect(next.guidance.guideRole).toBe(DEFAULT_GUIDANCE.guideRole);
  });

  test('guidance depth zero survives, because zero is where guidance belongs', () => {
    // The default already is 0, so set it away and back — a truthiness guard would pass
    // the first assertion and fail this one.
    const moved = mergeSettings(base(), { guidance: { depth: 4 } as never });
    expect(moved.guidance.depth).toBe(4);
    expect(mergeSettings(moved, { guidance: { depth: 0 } as never }).guidance.depth).toBe(0);
  });

  test('an unknown injection role falls back rather than reaching the provider', () => {
    // Roles are a union, so a typeof check would wave any string through and the request
    // would 400 at the provider with nothing pointing back here.
    const next = mergeSettings(base(), { guidance: { role: 'narrator' } as never });
    expect(next.guidance.role).toBe(DEFAULT_GUIDANCE.role);
  });

  test('omitting guidance leaves it untouched', () => {
    const current = mergeSettings(base(), { guidance: { guideDepth: 3 } as never });
    expect(mergeSettings(current, { streamingFps: 15 }).guidance.guideDepth).toBe(3);
  });

  test('summary preferences merge field-wise and normalize their constrained values', () => {
    const selected = mergeSettings(base(), {
      summary: { targetWords: 438, depth: -4, role: 'narrator' } as never,
    });

    expect(selected.summary.targetWords).toBe(450);
    expect(selected.summary.depth).toBe(0);
    expect(selected.summary.role).toBe(DEFAULT_SUMMARY.role);
    expect(selected.summary.prompt).toBe(DEFAULT_SUMMARY.prompt);
  });

  test('a summary still on the 2.x default takes the new one; a customised one stays', () => {
    const legacy = mergeSettings(base(), {
      summary: { prompt: LEGACY_SUMMARY_PROMPT, targetWords: 200 } as never,
    });
    expect(legacy.summary.prompt).toBe(DEFAULT_SUMMARY.prompt);
    expect(legacy.summary.targetWords).toBe(DEFAULT_SUMMARY.targetWords);
    const mine = mergeSettings(base(), {
      summary: { prompt: 'My own.', targetWords: 200, temperature: 9, autoAfter: 120 } as never,
    });
    expect(mine.summary.prompt).toBe('My own.');
    expect(mine.summary.targetWords).toBe(200);
    expect(mine.summary.temperature).toBe(2);
    expect(mine.summary.autoAfter).toBe(120);
    expect(mine.summary.hideCovered).toBe(false);
    // Generous by default: it runs by itself every 80 and, once hiding is on, keeps 200.
    expect([mine.summary.auto, mine.summary.keepMessages]).toEqual([true, 200]);
  });

  test('the memory mode defaults to the summary, and an unknown mode falls back to it', () => {
    expect(base().memoryMode).toBe('classic');
    expect(mergeSettings(base(), { memoryMode: 'nonsense' as never }).memoryMode).toBe('classic');
    expect(mergeSettings(base(), { memoryMode: 'nexus' }).memoryMode).toBe('nexus');
  });

  test('omitting the memory mode leaves it untouched', () => {
    const current = mergeSettings(base(), { memoryMode: 'nexus' });
    expect(mergeSettings(current, { streamingFps: 15 }).memoryMode).toBe('nexus');
  });

  test('dialogue colours default on and a partial patch keeps both override maps', () => {
    const current = mergeSettings(base(), {
      dialogueColors: {
        enabled: true,
        characters: { 'Alice.png': '#AABBCC' },
        personas: { jack: null },
      },
    });
    const next = mergeSettings(current, { dialogueColors: { enabled: false } as never });

    expect(next.dialogueColors.enabled).toBeFalse();
    expect(next.dialogueColors.characters).toEqual({ 'Alice.png': '#aabbcc' });
    expect(next.dialogueColors.personas).toEqual({ jack: null });
  });

  test('dialogue colour maps replace independently and discard malformed values', () => {
    const current = mergeSettings(base(), {
      dialogueColors: {
        ...DEFAULT_DIALOGUE_COLORS,
        characters: { kept: '#123456' },
        personas: { old: '#abcdef' },
      },
    });
    const next = mergeSettings(current, {
      dialogueColors: {
        characters: { good: '#ABCDEF', off: null, bad: 'red' },
      } as never,
    });

    expect(next.dialogueColors.characters).toEqual({ good: '#abcdef', off: null });
    expect(next.dialogueColors.personas).toEqual({ old: '#abcdef' });
  });

  test('portrait treatments and pinned palettes round-trip beside legacy colours', () => {
    const portrait: SpeakerPaletteOverride = {
      source: 'portrait',
      aura: 'gradient',
      dialogue: 'solid',
    };
    const pinned: SpeakerPaletteOverride = {
      source: 'custom',
      colors: ['#123ABC', '#F0D080', '#AABBCC'],
      aura: 'single',
      dialogue: 'gradient',
    };
    const next = mergeSettings(base(), {
      dialogueColors: {
        enabled: true,
        characters: { auto: portrait, pinned, legacy: '#ABCDEF', off: null },
        personas: { you: { ...portrait, dialogue: 'off' } },
      } as never,
    });
    expect(next.dialogueColors.characters).toEqual({
      auto: portrait,
      pinned: { ...pinned, colors: ['#123abc', '#f0d080', '#aabbcc'] },
      legacy: '#abcdef',
      off: null,
    });
    const reloaded = mergeSettings(base(), JSON.parse(JSON.stringify(next)));
    expect(reloaded.dialogueColors).toEqual(next.dialogueColors);
    const toggled = mergeSettings(next, { dialogueColors: { enabled: false } as never });
    expect(toggled.dialogueColors.characters).toEqual(next.dialogueColors.characters);
    expect(toggled.dialogueColors.personas).toEqual(next.dialogueColors.personas);
  });

  test('malformed palette overrides cannot reach the renderer', () => {
    const palette: SpeakerPaletteOverride = {
      source: 'custom',
      colors: ['#123456'],
      aura: 'single',
      dialogue: 'off',
    };
    const next = mergeSettings(base(), {
      dialogueColors: {
        characters: {
          valid: palette,
          empty: { ...palette, colors: [] },
          long: { ...palette, colors: Array(4).fill('#123456') },
          css: { ...palette, colors: ['red'] },
          mixed: { ...palette, colors: ['#123456', null] },
          source: { ...palette, source: 'random' },
          aura: { ...palette, aura: 'rainbow' },
          dialogue: { ...palette, dialogue: 'rainbow' },
          array: [],
        },
      } as never,
    });
    expect(next.dialogueColors.characters).toEqual({ valid: palette });
    expect(next.dialogueColors.personas).toEqual({});
  });

  test('quick commands replace wholesale, an empty list clearing them all', () => {
    const current = mergeSettings(base(), {
      quickCommands: [{ id: 'a', name: 'Ending', text: 'Write an ending.' }],
    });
    expect(current.quickCommands).toEqual([{ id: 'a', name: 'Ending', text: 'Write an ending.' }]);
    expect(mergeSettings(current, { quickCommands: [] }).quickCommands).toEqual([]);
  });

  test('recent personas deduplicate, keep their order, and cap', () => {
    const many = Array.from({ length: MAX_RECENT_PERSONAS + 4 }, (_, i) => `p${i}`);
    const next = mergeSettings(base(), { recentPersonaIds: [...many, 'p0'] });

    expect(next.recentPersonaIds).toEqual(many.slice(0, MAX_RECENT_PERSONAS));
    expect(next.recentPersonaIds).toHaveLength(MAX_RECENT_PERSONAS);
  });

  test('malformed recent-persona entries are dropped rather than reaching the client', () => {
    // The list is mapped over to build the composer's switcher, so a non-string entry is a
    // render crash rather than a bad row.
    const next = mergeSettings(base(), {
      recentPersonaIds: [' a ', '', 42, null, { id: 'b' }, 'c'] as never,
    });
    expect(next.recentPersonaIds).toEqual(['a', 'c']);
  });

  test('a malformed recent-persona patch leaves the list alone', () => {
    const current = mergeSettings(base(), { recentPersonaIds: ['a', 'b'] });
    for (const patch of [{ recentPersonaIds: null }, { recentPersonaIds: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).recentPersonaIds).toEqual(['a', 'b']);
    }
    // An explicit empty list is still a legitimate clear.
    expect(mergeSettings(current, { recentPersonaIds: [] }).recentPersonaIds).toEqual([]);
  });

  test('hidden tags trim and deduplicate case-insensitively', () => {
    const next = mergeSettings(base(), {
      hiddenTags: [' OC ', 'oc', 'Fantasy', '', ' fantasy ', 42] as never,
    });

    expect(next.hiddenTags).toEqual(['OC', 'Fantasy']);
    expect(mergeSettings(next, { hiddenTags: [] }).hiddenTags).toEqual([]);
  });

  test('a malformed hidden-tags patch cannot wipe the list', () => {
    const current = mergeSettings(base(), { hiddenTags: ['OC', 'spoiler'] });
    for (const patch of [{ hiddenTags: null }, { hiddenTags: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).hiddenTags).toEqual(current.hiddenTags);
    }
  });

  test('character ratings replace wholesale and discard out-of-range values', () => {
    const next = mergeSettings(base(), {
      characterRatings: { 'Alice.png': 5, 'Bob.png': 1, 'Carol.png': 0, 'Dan.png': 6 } as never,
    });
    expect(next.characterRatings).toEqual({ 'Alice.png': 5, 'Bob.png': 1 });
  });

  test('a malformed ratings patch cannot wipe the map', () => {
    // The stale-tab case, same as quick commands: `{"characterRatings": null}` must not
    // erase every rating the user has given.
    const current = mergeSettings(base(), { characterRatings: { 'Alice.png': 4 } });
    for (const patch of [{ characterRatings: null }, { characterRatings: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).characterRatings).toEqual({
        'Alice.png': 4,
      });
    }
  });

  test('a fractional or string rating is dropped rather than reaching the UI', () => {
    const next = mergeSettings(base(), {
      characterRatings: { 'Float.png': 2.5, 'String.png': '4', Good: 3 } as never,
    });
    expect(next.characterRatings).toEqual({ Good: 3 });
  });

  test('face-strip crops are clamped to 0–100, rounded, and junk is dropped', () => {
    const next = mergeSettings(base(), {
      characterCrops: {
        'A.png': 31.46,
        'High.png': 140,
        'Low.png': -3,
        'Nan.png': Number.NaN,
        'S.png': '30',
        '': 5,
      } as never,
    });
    expect(next.characterCrops).toEqual({ 'A.png': 31.5, 'High.png': 100, 'Low.png': 0 });
  });

  test('a stale patch cannot wipe the crops', () => {
    const current = mergeSettings(base(), { characterCrops: { 'A.png': 25 } });
    for (const patch of [{ characterCrops: null }, { characterCrops: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).characterCrops).toEqual({ 'A.png': 25 });
    }
  });

  test('background effect pairings replace wholesale, but a malformed patch cannot wipe them', () => {
    // The client always sends the whole map (it holds the loaded settings), so a real
    // object replacing is the dialogueColors semantics — the guard exists for the stale
    // tab's `{"backgroundEffects": null}`.
    const current = mergeSettings(base(), {
      backgroundEffects: { 'builtin:stormy-lighthouse': 'rain' },
    });
    const next = mergeSettings(current, { backgroundEffects: { 'user:x.jpg': 'snow' } });
    expect(next.backgroundEffects).toEqual({ 'user:x.jpg': 'snow' });
    for (const patch of [{ backgroundEffects: null }, { backgroundEffects: 'rain' }]) {
      expect(mergeSettings(current, patch as never).backgroundEffects).toEqual({
        'builtin:stormy-lighthouse': 'rain',
      });
    }
  });

  test('non-string pairing entries are dropped on the way in', () => {
    const next = mergeSettings(base(), {
      backgroundEffects: {
        Good: 'rain',
        'No-effect': 42,
        '': 'snow',
        Nested: { id: 'x' },
      } as never,
    });
    expect(next.backgroundEffects).toEqual({ Good: 'rain' });
  });

  test('backgroundEffectLayer accepts only behind and front', () => {
    const next = mergeSettings(base(), { backgroundEffectLayer: 'front' });
    expect(next.backgroundEffectLayer).toBe('front');
    expect(
      mergeSettings(next, { backgroundEffectLayer: 'above' } as never).backgroundEffectLayer,
    ).toBe('front');
  });

  test('characterListSort accepts only the two known values', () => {
    expect(mergeSettings(base(), { characterListSort: 'rating' }).characterListSort).toBe('rating');
    expect(mergeSettings(base(), { characterListSort: 'name' }).characterListSort).toBe('name');
    const current = mergeSettings(base(), { characterListSort: 'rating' });
    for (const patch of [{ characterListSort: 'bogus' }, { characterListSort: null }, {}]) {
      expect(mergeSettings(current, patch as never).characterListSort).toBe('rating');
    }
  });

  test('a malformed quick-commands patch cannot wipe the list', () => {
    // The stale-tab case: a body like `{"quickCommands": null}` rides the plain spread
    // unless pinned, and the user's commands would be gone with no way back.
    const current = mergeSettings(base(), {
      quickCommands: [{ id: 'a', name: 'Ending', text: 'Write an ending.' }],
    });
    for (const patch of [{ quickCommands: null }, { quickCommands: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).quickCommands).toEqual(current.quickCommands);
    }
  });

  test('malformed quick-command entries are coerced or dropped, duplicate ids first wins', () => {
    const next = mergeSettings(base(), {
      quickCommands: [
        { id: 'a', name: 'Kept', text: 'first' },
        { id: 'a', name: 'Shadowed', text: 'second' },
        { id: '  ', name: 'No id', text: 'dropped' },
        { name: 'Also no id', text: 'dropped' },
        { id: 'b', name: 42, text: null },
        'junk',
      ] as never,
    });
    expect(next.quickCommands).toEqual([
      { id: 'a', name: 'Kept', text: 'first' },
      { id: 'b', name: '', text: '' },
    ]);
  });

  test('regex scripts replace wholesale, an empty list clearing them all', () => {
    const current = mergeSettings(base(), {
      regexScripts: [{ id: 'a', scriptName: 'hide tag' }] as never,
    });
    expect(current.regexScripts).toHaveLength(1);
    expect(current.regexScripts[0]?.scriptName).toBe('hide tag');
    expect(mergeSettings(current, { regexScripts: [] }).regexScripts).toEqual([]);
  });

  test('a malformed regex-scripts patch cannot wipe the list', () => {
    const current = mergeSettings(base(), {
      regexScripts: [{ id: 'a', scriptName: 'hide tag' }] as never,
    });
    for (const patch of [{ regexScripts: null }, { regexScripts: 'nope' }, {}]) {
      expect(mergeSettings(current, patch as never).regexScripts).toEqual(current.regexScripts);
    }
  });

  test('malformed regex-script entries are coerced or dropped, duplicate ids first wins', () => {
    const next = mergeSettings(base(), {
      regexScripts: [
        { id: 'a', scriptName: 'Kept' },
        { id: 'a', scriptName: 'Shadowed' },
        { id: '  ', scriptName: 'No id' },
        { scriptName: 'Also no id' },
        'junk',
      ] as never,
    });
    expect(next.regexScripts.map((script) => script.scriptName)).toEqual(['Kept']);
  });

  test('an uncompilable find pattern is stored verbatim', () => {
    // The user is mid-typing on every keystroke. A script that vanished as you typed `/[`
    // would be unusable, and ST's contract is that a bad pattern does nothing instead.
    const next = mergeSettings(base(), {
      regexScripts: [{ id: 'a', scriptName: 'wip', findRegex: '/[unclosed/' }] as never,
    });
    expect(next.regexScripts[0]?.findRegex).toBe('/[unclosed/');
  });

  test('a placement value we do not implement survives the round trip', () => {
    const next = mergeSettings(base(), {
      regexScripts: [{ id: 'a', scriptName: 'legacy', placement: [1, 4] }] as never,
    });
    expect(next.regexScripts[0]?.placement).toEqual([1, 4]);
  });
});

describe('chat reasoning preferences', () => {
  test('SettingsPatch allows partial slots and nullable effort leaves without losing other types', () => {
    expectTypeOf<SettingsPatch['models']>().toEqualTypeOf<Partial<ModelSlots> | undefined>();
    expectTypeOf<SettingsPatch['chatReasoningEfforts']>().toEqualTypeOf<
      ChatReasoningEffortPatch | undefined
    >();
    expectTypeOf<SettingsPatch['coCreatorReasoningEfforts']>().toEqualTypeOf<
      CoCreatorReasoningEffortPatch | undefined
    >();
    expectTypeOf<SettingsPatch['streamingFps']>().toEqualTypeOf<number | undefined>();
    expectTypeOf<SettingsPatch['personaId']>().toEqualTypeOf<string | null | undefined>();
    expectTypeOf<SettingsPatch['summary']>().toEqualTypeOf<AppSettings['summary'] | undefined>();
    expectTypeOf<SettingsPatch['connections']>().toEqualTypeOf<Connection[] | undefined>();
    expectTypeOf<SettingsPatch['futureSetting']>().toEqualTypeOf<unknown>();
  });

  test('preferences default to empty and merge per connection and model', () => {
    expect(DEFAULT_SETTINGS.chatReasoningEfforts).toEqual({});
    const current = { ...base(), connections: [connection('a', 'A'), connection('b', 'B')] };
    const first = mergeSettings(current, {
      chatReasoningEfforts: { a: { m: 'high', other: 'min' }, b: { m: 'auto' } },
    });
    const second = mergeSettings(first, { chatReasoningEfforts: { a: { ' m ': 'low' } } });
    expect(second.chatReasoningEfforts).toEqual({
      a: { m: 'low', other: 'min' },
      b: { m: 'auto' },
    });
    expect(mergeSettings(second, { streamingFps: 20 }).chatReasoningEfforts).toEqual(
      second.chatReasoningEfforts,
    );
    expect(first.chatReasoningEfforts).toEqual({
      a: { m: 'high', other: 'min' },
      b: { m: 'auto' },
    });
  });

  test('only null model leaves reset preferences, pruning the empty connection map', () => {
    const current = mergeSettings(base(), {
      chatReasoningEfforts: { [DEFAULT_CONNECTION_ID]: { m: 'auto', other: 'high' } },
    });
    const next = mergeSettings(current, {
      chatReasoningEfforts: { [DEFAULT_CONNECTION_ID]: { m: null } },
    });
    expect(next.chatReasoningEfforts).toEqual({ [DEFAULT_CONNECTION_ID]: { other: 'high' } });
    expect(
      mergeSettings(next, {
        chatReasoningEfforts: { [DEFAULT_CONNECTION_ID]: { other: null } },
      }).chatReasoningEfforts,
    ).toEqual({});
    expect(current.chatReasoningEfforts).toEqual({
      [DEFAULT_CONNECTION_ID]: { m: 'auto', other: 'high' },
    });
  });

  test('malformed preferences and unknown connections cannot wipe existing choices', () => {
    const current = mergeSettings(base(), {
      chatReasoningEfforts: { [DEFAULT_CONNECTION_ID]: { m: 'high' } },
      futureSetting: { kept: true },
    });
    for (const chatReasoningEfforts of [
      null,
      [],
      'low',
      {},
      { [DEFAULT_CONNECTION_ID]: null },
      { [DEFAULT_CONNECTION_ID]: [] },
      { [DEFAULT_CONNECTION_ID]: {} },
      { [DEFAULT_CONNECTION_ID]: { m: 'bad' } },
      { missing: { m: 'low' } },
    ]) {
      const next = mergeSettings(current, { chatReasoningEfforts } as never);
      expect(next.chatReasoningEfforts).toEqual(current.chatReasoningEfforts);
      expect(next.futureSetting).toEqual({ kept: true });
    }
  });
});

describe('Co-Creator reasoning preferences', () => {
  test('default empty per target, merge independently of chat and other targets, and reset cleanly', () => {
    expect(DEFAULT_SETTINGS.coCreatorReasoningEfforts).toEqual(emptyCoCreatorReasoningEfforts());
    const current = mergeSettings(
      { ...base(), connections: [connection('a', 'A'), connection('b', 'B')] },
      { chatReasoningEfforts: { a: { m: 'low' } } },
    );
    const first = mergeSettings(current, {
      coCreatorReasoningEfforts: {
        character: { a: { ' m ': 'high' } },
        presetBench: { b: { m: 'auto' } },
      },
    });
    expect(first.chatReasoningEfforts).toEqual({ a: { m: 'low' } });
    expect(first.coCreatorReasoningEfforts).toEqual({
      character: { a: { m: 'high' } },
      sideChat: {},
      presetAssistant: {},
      presetBench: { b: { m: 'auto' } },
    });
    const reset = mergeSettings(first, {
      coCreatorReasoningEfforts: { character: { a: { m: null } } },
    });
    expect(reset.coCreatorReasoningEfforts).toEqual({
      character: {},
      sideChat: {},
      presetAssistant: {},
      presetBench: { b: { m: 'auto' } },
    });
    expect(first.coCreatorReasoningEfforts.character).toEqual({ a: { m: 'high' } });
  });
});

describe('arena settings', () => {
  test('a partial arena patch keeps every untouched field', () => {
    const current = mergeSettings(base(), {
      arena: {
        contenders: [
          { id: 'k', name: 'Sonnet', model: { connectionId: 'or', modelId: 'a/b' }, enabled: true },
        ],
        probes: [{ id: 'p', text: 'Say something.' }],
      } as never,
    });

    const next = mergeSettings(current, { arena: { columns: 3 } as never });

    expect(next.arena.columns).toBe(3);
    expect(next.arena.contenders).toHaveLength(1);
    expect(next.arena.probes).toEqual([{ id: 'p', text: 'Say something.' }]);
  });

  test('a cue switched off stays off; any other value means on', () => {
    const next = mergeSettings(base(), {
      arena: {
        probes: [
          { id: 'a', text: 'One.', enabled: false },
          { id: 'b', text: 'Two.', enabled: true },
          { id: 'c', text: 'Three.', enabled: 'no' },
        ],
      } as never,
    });
    expect(next.arena.probes).toEqual([
      { id: 'a', text: 'One.', enabled: false },
      { id: 'b', text: 'Two.' },
      { id: 'c', text: 'Three.' },
    ]);
  });

  test('a stale tab cannot wipe the pool with a null array', () => {
    // The whole reason the three arrays are guarded on Array.isArray inside the branch:
    // normalizeArena turns a non-array into an empty one, and a wiped contender pool takes
    // the leaderboard's labels with it.
    const current = mergeSettings(base(), {
      arena: {
        contenders: [
          { id: 'k', name: 'Sonnet', model: { connectionId: 'or', modelId: 'a/b' }, enabled: true },
        ],
        cardPool: ['Seraphina.png'],
        probes: [{ id: 'p', text: 'Say something.' }],
      } as never,
    });

    for (const patch of [
      { arena: { contenders: null, cardPool: null, probes: null } },
      { arena: { contenders: 'nope', cardPool: 'nope', probes: 'nope' } },
      { arena: {} },
    ]) {
      const next = mergeSettings(current, patch as never);
      expect(next.arena.contenders).toEqual(current.arena.contenders);
      expect(next.arena.cardPool).toEqual(current.arena.cardPool);
      expect(next.arena.probes).toEqual(current.arena.probes);
    }
  });

  test('an explicitly empty pool is emptying it on purpose, and stays empty', () => {
    const current = mergeSettings(base(), {
      arena: { contenders: [{ id: 'k', name: '', model: null, enabled: true }] },
    } as never);

    expect(mergeSettings(current, { arena: { contenders: [] } } as never).arena.contenders).toEqual(
      [],
    );
  });

  test('contenders without a usable id are dropped, duplicates keep the first', () => {
    const next = mergeSettings(base(), {
      arena: {
        contenders: [
          { name: 'no id' },
          { id: '  ', name: 'blank id' },
          { id: 'k', name: 'first' },
          { id: 'k', name: 'second' },
        ],
      },
    } as never);

    expect(next.arena.contenders).toEqual([{ id: 'k', name: 'first', model: null, enabled: true }]);
  });

  test('a contender pointing at a deleted connection is kept, not dropped', () => {
    // It is unusable, not invalid — and recorded rounds still name it. Dropping it here
    // would rewrite the leaderboard's labels the moment someone tidied their connections.
    const next = mergeSettings(base(), {
      arena: {
        contenders: [
          { id: 'k', name: 'Sonnet', model: { connectionId: 'deleted-long-ago', modelId: 'a/b' } },
        ],
      },
    } as never);

    expect(next.arena.contenders[0]?.model?.connectionId).toBe('deleted-long-ago');
  });

  test('the merge map keeps only genuine id → id links', () => {
    const next = mergeSettings(base(), {
      arena: {
        mergedContenders: {
          b: 'a',
          self: 'self',
          blank: '',
          '': 'a',
          numeric: 7,
          nested: { id: 'a' },
          ok: 'c',
        },
      },
    } as never);

    // Self-references are dropped: they are not merges, and they would make the Pool's
    // "already merged" checks lie about an entry that fights as itself.
    expect(next.arena.mergedContenders).toEqual({ b: 'a', ok: 'c' });
  });

  test('a merge target that is not in the pool is kept, not dropped', () => {
    // Same terms as a contender on a deleted connection: unresolvable, not invalid. The
    // rounds still name it, and the row you folded away is exactly the one you are likely
    // to remove — so a kept link has to survive that, or the history splits silently.
    const next = mergeSettings(base(), {
      arena: { contenders: [{ id: 'b', name: 'B' }], mergedContenders: { b: 'a' } },
    } as never);

    expect(next.arena.mergedContenders).toEqual({ b: 'a' });
  });

  test('a null merge map does not wipe the links, and a real one replaces wholesale', () => {
    const current = mergeSettings(base(), {
      arena: { mergedContenders: { b: 'a', c: 'a' } },
    } as never);

    expect(
      mergeSettings(current, { arena: { mergedContenders: null } } as never).arena.mergedContenders,
    ).toEqual({ b: 'a', c: 'a' });

    // The client always sends the whole map (it holds the loaded settings), so an unmerge
    // is an honest object that omits the link — the `backgroundEffects` semantics.
    expect(
      mergeSettings(current, { arena: { mergedContenders: { c: 'a' } } } as never).arena
        .mergedContenders,
    ).toEqual({ c: 'a' });
  });

  test('columns are clamped rather than rejected', () => {
    expect(mergeSettings(base(), { arena: { columns: 9 } } as never).arena.columns).toBe(4);
    expect(mergeSettings(base(), { arena: { columns: 1 } } as never).arena.columns).toBe(2);
    expect(mergeSettings(base(), { arena: { columns: 'x' } } as never).arena.columns).toBe(2);
  });

  test('the card pool deduplicates and drops blanks', () => {
    const next = mergeSettings(base(), {
      arena: { cardPool: ['a.png', 'a.png', '  ', 'b.png'] },
    } as never);

    expect(next.arena.cardPool).toEqual(['a.png', 'b.png']);
  });

  test('holdBlindUntilComplete is on unless explicitly turned off', () => {
    expect(mergeSettings(base(), { arena: {} } as never).arena.holdBlindUntilComplete).toBe(true);
    expect(
      mergeSettings(base(), { arena: { holdBlindUntilComplete: false } } as never).arena
        .holdBlindUntilComplete,
    ).toBe(false);
  });
});

describe('co-creator settings', () => {
  test('a partial coCreator patch keeps every untouched field', () => {
    // The bug a shallow spread would cause: picking a model in the Co-Creator silently
    // resets the system prompt someone spent an afternoon tuning.
    const next = mergeSettings(base(), { coCreator: { presetId: 'design' } as never });

    expect(next.coCreator.presetId).toBe('design');
    expect(next.coCreator.systemPrompt).toBe(DEFAULT_COCREATOR.systemPrompt);
    expect(next.coCreator.analysisPrompt).toBe(DEFAULT_COCREATOR.analysisPrompt);
  });

  test('toggling one example field does not reset the other seven', () => {
    // exampleFields is nested one level deeper than the rest of the block, so it needs its
    // own spread — without it, checking "example dialogue" would uncheck everything else.
    const next = mergeSettings(base(), {
      coCreator: { exampleFields: { mes_example: true } } as never,
    });

    expect(next.coCreator.exampleFields.mes_example).toBe(true);
    expect(next.coCreator.exampleFields.description).toBe(true);
    expect(next.coCreator.exampleFields.personality).toBe(true);
    expect(next.coCreator.exampleFields.character_book).toBe(false);
  });

  test('an example field set to false stays false — it is a value, not an absence', () => {
    const off = mergeSettings(base(), {
      coCreator: { exampleFields: { description: false } } as never,
    });

    expect(off.coCreator.exampleFields.description).toBe(false);
    expect(mergeSettings(off, { streamingFps: 15 }).coCreator.exampleFields.description).toBe(
      false,
    );
  });

  test('omitting coCreator leaves it untouched', () => {
    const current = mergeSettings(base(), { coCreator: { systemPrompt: 'Mine.' } as never });

    expect(mergeSettings(current, { streamingFps: 15 }).coCreator.systemPrompt).toBe('Mine.');
  });

  test('blank Co-Creator prompts restore the built-ins', () => {
    const next = mergeSettings(base(), {
      coCreator: { systemPrompt: ' ', analysisPrompt: '' } as never,
    });
    expect(next.coCreator.systemPrompt).toBe(DEFAULT_COCREATOR.systemPrompt);
    expect(next.coCreator.analysisPrompt).toBe(DEFAULT_COCREATOR.analysisPrompt);
  });

  test('a wrong-typed field falls back to its default rather than poisoning the file', () => {
    const next = mergeSettings(base(), { coCreator: { systemPrompt: 42 } as never });

    expect(next.coCreator.systemPrompt).toBe(DEFAULT_COCREATOR.systemPrompt);
  });

  test('exampleSets normalizes valid sets and drops malformed entries', () => {
    const next = mergeSettings(base(), {
      coCreator: {
        exampleSets: [
          {
            id: 'set-1',
            name: 'Fantasy Benchmarks',
            cards: ['elf.png', 'knight.png'],
            fields: { description: true, scenario: false },
          },
          { id: '', name: 'Empty ID' }, // dropped
          { id: 'set-1', name: 'Duplicate ID' }, // dropped
          'invalid' as never, // dropped
        ],
      } as never,
    });

    expect(next.coCreator.exampleSets).toEqual([
      {
        id: 'set-1',
        name: 'Fantasy Benchmarks',
        cards: ['elf.png', 'knight.png'],
        fields: {
          ...DEFAULT_COCREATOR.exampleFields,
          description: true,
          scenario: false,
        },
      },
    ]);
  });

  test('streaming defaults to true when absent from stored settings', () => {
    const next = mergeSettings(base(), {});
    expect(next.coCreator.streaming).toBe(true);
  });

  test('streaming can be toggled off without losing other fields', () => {
    const next = mergeSettings(base(), { coCreator: { streaming: false } as never });

    expect(next.coCreator.streaming).toBe(false);
    expect(next.coCreator.systemPrompt).toBe(DEFAULT_COCREATOR.systemPrompt);
    expect(next.coCreator.presetId).toBeNull();
  });

  test('streaming reverts to the default when set to a non-boolean', () => {
    const next = mergeSettings(base(), { coCreator: { streaming: 'yes' } as never });

    expect(next.coCreator.streaming).toBe(true);
  });

  test('explicit streaming true survives a round-trip', () => {
    const first = mergeSettings(base(), { coCreator: { streaming: true } as never });
    const second = mergeSettings(first, { streamingFps: 15 });

    expect(second.coCreator.streaming).toBe(true);
  });
});

describe('example set character identity changes', () => {
  test('a character rename updates references across saved example sets', () => {
    const current = mergeSettings(base(), {
      coCreator: {
        exampleSets: [
          {
            id: 's1',
            name: 'Set 1',
            cards: ['Old.png', 'Other.png'],
            fields: { ...DEFAULT_COCREATOR.exampleFields },
          },
          {
            id: 's2',
            name: 'Set 2',
            cards: ['Unrelated.png'],
            fields: { ...DEFAULT_COCREATOR.exampleFields },
          },
        ],
      } as never,
    });

    const next = reassignCharacterExampleSets(current, 'Old.png', 'New.png');
    expect(next?.coCreator.exampleSets[0]?.cards).toEqual(['New.png', 'Other.png']);
    expect(next?.coCreator.exampleSets[1]?.cards).toEqual(['Unrelated.png']);

    expect(reassignCharacterExampleSets(current, 'Missing.png', 'New.png')).toBeNull();
  });

  test('deleting a character removes it from saved example sets', () => {
    const current = mergeSettings(base(), {
      coCreator: {
        exampleSets: [
          {
            id: 's1',
            name: 'Set 1',
            cards: ['Doomed.png', 'Kept.png'],
            fields: { ...DEFAULT_COCREATOR.exampleFields },
          },
        ],
      } as never,
    });

    const next = reassignCharacterExampleSets(current, 'Doomed.png', null);
    expect(next?.coCreator.exampleSets[0]?.cards).toEqual(['Kept.png']);
  });

  test('coCreator quick commands replace wholesale, an empty list clearing them all', () => {
    const current = mergeSettings(base(), {
      coCreator: {
        quickCommands: [{ id: 'c1', name: 'Openings', text: 'Give me 3 alternate openings.' }],
      } as never,
    });
    expect(current.coCreator.quickCommands).toEqual([
      { id: 'c1', name: 'Openings', text: 'Give me 3 alternate openings.' },
    ]);
    expect(
      mergeSettings(current, { coCreator: { quickCommands: [] } as never }).coCreator.quickCommands,
    ).toEqual([]);
  });

  test('a malformed coCreator quick-commands patch cannot wipe the list', () => {
    const current = mergeSettings(base(), {
      coCreator: {
        quickCommands: [{ id: 'c1', name: 'Openings', text: 'Give me 3 alternate openings.' }],
      } as never,
    });
    for (const patch of [
      { coCreator: { quickCommands: null } },
      { coCreator: { quickCommands: 'bad' } },
      { coCreator: {} },
    ]) {
      expect(mergeSettings(current, patch as never).coCreator.quickCommands).toEqual(
        current.coCreator.quickCommands,
      );
    }
  });

  test('coCreator quick commands remain separate from chat quick commands', () => {
    const next = mergeSettings(base(), {
      quickCommands: [{ id: 'chat-cmd', name: 'Chat Cmd', text: 'Chat text' }],
      coCreator: {
        quickCommands: [{ id: 'cc-cmd', name: 'CoCreator Cmd', text: 'CoCreator text' }],
      } as never,
    });
    expect(next.quickCommands).toEqual([{ id: 'chat-cmd', name: 'Chat Cmd', text: 'Chat text' }]);
    expect(next.coCreator.quickCommands).toEqual([
      { id: 'cc-cmd', name: 'CoCreator Cmd', text: 'CoCreator text' },
    ]);
  });
});

describe('dialogue colour identity changes', () => {
  test('structured palettes follow identities on rename and deletion', () => {
    const pinned: SpeakerPaletteOverride = {
      source: 'custom',
      colors: ['#123456', '#abcdef'],
      aura: 'gradient',
      dialogue: 'off',
    };
    const current = mergeSettings(base(), {
      dialogueColors: {
        enabled: true,
        characters: { 'Old.png': pinned, kept: '#123456' },
        personas: { you: pinned, kept: null },
      } as never,
    });
    const renamed = reassignCharacterDialogueColor(current, 'Old.png', 'New.png')!;
    expect(renamed.dialogueColors.characters).toEqual({ 'New.png': pinned, kept: '#123456' });
    expect(
      reassignCharacterDialogueColor(renamed, 'New.png', null)?.dialogueColors.characters,
    ).toEqual({ kept: '#123456' });
    expect(removePersonaDialogueColor(renamed, 'you')?.dialogueColors.personas).toEqual({
      kept: null,
    });
  });

  test('a character rename re-keys its override without disturbing the rest', () => {
    const current = mergeSettings(base(), {
      dialogueColors: {
        enabled: true,
        characters: { 'Old.png': '#123456', 'Other.png': null },
        personas: {},
      },
    });
    const next = reassignCharacterDialogueColor(current, 'Old.png', 'New.png');

    expect(next?.dialogueColors.characters).toEqual({
      'New.png': '#123456',
      'Other.png': null,
    });
    expect(reassignCharacterDialogueColor(current, 'Missing.png', 'New.png')).toBeNull();
  });

  test('deleting a character or persona removes only its override', () => {
    const current = mergeSettings(base(), {
      dialogueColors: {
        enabled: true,
        characters: { doomed: null, kept: '#123456' },
        personas: { doomed: '#abcdef', kept: null },
      },
    });

    expect(
      reassignCharacterDialogueColor(current, 'doomed', null)?.dialogueColors.characters,
    ).toEqual({
      kept: '#123456',
    });
    expect(removePersonaDialogueColor(current, 'doomed')?.dialogueColors.personas).toEqual({
      kept: null,
    });
  });
});

describe('character rating identity changes', () => {
  test('a character rename carries its rating to the new identity', () => {
    const current = mergeSettings(base(), {
      characterRatings: { 'Old.png': 4, 'Other.png': 2 },
    });
    const next = reassignCharacterRating(current, 'Old.png', 'New.png');

    expect(next?.characterRatings).toEqual({ 'New.png': 4, 'Other.png': 2 });
    // A rating for a filename nobody had is nothing to persist.
    expect(reassignCharacterRating(current, 'Missing.png', 'New.png')).toBeNull();
  });

  test('deleting a character removes only its rating', () => {
    const current = mergeSettings(base(), {
      characterRatings: { doomed: 5, kept: 1 },
    });
    expect(reassignCharacterRating(current, 'doomed', null)?.characterRatings).toEqual({
      kept: 1,
    });
  });

  test('an unrated character is indistinguishable from no entry', () => {
    const current = mergeSettings(base(), { characterRatings: { rated: 3 } });
    expect(reassignCharacterRating(current, 'rated', null)).not.toBeNull();
    expect(reassignCharacterRating(current, 'absent', null)).toBeNull();
  });

  test('a crop moves with its card, goes with a deleted one, and an uncropped card is a no-op', () => {
    const current = mergeSettings(base(), { characterCrops: { 'Old.png': 40, 'Other.png': 10 } });
    expect(reassignCharacterCrop(current, 'Old.png', 'New.png')?.characterCrops).toEqual({
      'New.png': 40,
      'Other.png': 10,
    });
    expect(reassignCharacterCrop(current, 'Old.png', null)?.characterCrops).toEqual({
      'Other.png': 10,
    });
    expect(reassignCharacterCrop(current, 'Missing.png', null)).toBeNull();
  });
});

describe('arena card pool identity changes', () => {
  test('a character rename carries its pool slot to the new identity, in place', () => {
    const current = mergeSettings(base(), {
      arena: { ...base().arena, cardPool: ['Old.png', 'Middle.png', 'Other.png'] },
    });
    const next = reassignArenaCardPool(current, 'Old.png', 'New.png');

    expect(next?.arena.cardPool).toEqual(['New.png', 'Middle.png', 'Other.png']);
    // A pool that never named the card is nothing to persist.
    expect(reassignArenaCardPool(current, 'Missing.png', 'New.png')).toBeNull();
  });

  test('deleting a character removes only its pool slot', () => {
    const current = mergeSettings(base(), {
      arena: { ...base().arena, cardPool: ['Doomed.png', 'Kept.png'] },
    });
    expect(reassignArenaCardPool(current, 'Doomed.png', null)?.arena.cardPool).toEqual([
      'Kept.png',
    ]);
  });

  test('an unlisted card is indistinguishable from an empty pool', () => {
    const current = mergeSettings(base(), {
      arena: { ...base().arena, cardPool: ['Other.png'] },
    });
    expect(reassignArenaCardPool(current, 'absent', null)).toBeNull();
    expect(reassignArenaCardPool(current, 'absent', 'Renamed.png')).toBeNull();
  });
});

describe('applyConnectionPatch', () => {
  function list(): Connection[] {
    return [connection('a', 'Local'), connection('b', 'OpenRouter')];
  }

  test('merges into one entry, normalising per field', () => {
    const next = applyConnectionPatch(list(), 'b', { name: 'Mine', showReasoning: false });
    expect(next?.[1]).toMatchObject({ id: 'b', name: 'Mine', showReasoning: false });
    expect(next?.[0]).toEqual(list()[0]);
  });

  test('a bad provider falls back rather than reaching the wire', () => {
    const next = applyConnectionPatch(list(), 'a', { provider: 'nope' });
    expect(next?.[0]?.provider).toBe('custom');
  });

  test('clearing the baseUrl falls back to the provider default', () => {
    const next = applyConnectionPatch(list(), 'a', { baseUrl: '   ' });
    expect(next?.[0]?.baseUrl).toBe('https://api.openai.com/v1');
  });

  test('reportUsage can be switched off', () => {
    const on = applyConnectionPatch(list(), 'a', { reportUsage: true });
    expect(on?.[0]?.reportUsage).toBe(true);
    const off = applyConnectionPatch(on!, 'a', { reportUsage: false });
    // Remembered as a choice: unset would mean the endpoint's own default.
    expect(off?.[0]?.reportUsage).toBe(false);
  });

  test('the id cannot be patched away — it keys the secret store', () => {
    const next = applyConnectionPatch(list(), 'a', { id: 'evil' });
    expect(next?.[0]?.id).toBe('a');
  });

  test('an unknown id changes nothing', () => {
    expect(applyConnectionPatch(list(), 'zzz', { name: 'x' })).toBeNull();
  });

  test('a connection never takes a model: models are picked per slot', () => {
    expect(applyConnectionPatch(list(), 'a', { model: 'x/y' })?.[0]).not.toHaveProperty('model');
  });

  test('edits do not mutate the input', () => {
    const original = list();
    const snapshot = structuredClone(original);
    applyConnectionPatch(original, 'a', { name: 'changed' });
    expect(original).toEqual(snapshot);
  });

  test('custom headers replace the record wholesale and survive the patch', () => {
    const next = applyConnectionPatch(list(), 'a', {
      headers: { 'X-Goog-Api-Key': '{{key}}' },
    });
    expect(next?.[0]?.headers).toEqual({ 'X-Goog-Api-Key': '{{key}}' });
    const cleared = applyConnectionPatch(next!, 'a', { headers: {} });
    expect(cleared?.[0]?.headers).toEqual({});
  });

  test('non-string header values are dropped rather than forwarded to fetch', () => {
    const next = applyConnectionPatch(list(), 'a', {
      headers: { 'x-keep': '1', 'x-number': 5, 'x-object': { nested: true } },
    });
    expect(next?.[0]?.headers).toEqual({ 'x-keep': '1' });
  });
});

describe('dropConnection', () => {
  function list(): Connection[] {
    return [connection('a', 'A'), connection('b', 'B'), connection('c', 'C')];
  }

  const settings = (connections: Connection[]) => ({
    connections,
    models: {
      ...DEFAULT_SETTINGS.models,
      chat: { connectionId: 'a', modelId: 'chat' },
      nexus: { connectionId: 'b', modelId: 'memory' },
    },
    recentModels: [
      { connectionId: 'b', modelId: 'memory' },
      { connectionId: 'a', modelId: 'chat' },
    ],
    favoriteModels: [
      { connectionId: 'a', modelId: 'chat' },
      { connectionId: 'b', modelId: 'memory' },
    ],
    chatReasoningEfforts: {
      a: { chat: 'high' },
      b: { memory: 'low' },
    } satisfies ChatReasoningEfforts,
    coCreatorReasoningEfforts: {
      character: { a: { chat: 'medium' }, b: { memory: 'high' } },
      sideChat: { b: { memory: 'low' } },
      presetAssistant: { a: { chat: 'max' } },
      presetBench: { b: { memory: 'auto' } },
    } satisfies CoCreatorReasoningEfforts,
  });

  test('every slot and recent pick on the dropped connection goes with it', () => {
    const next = dropConnection(settings(list()), 'b');
    expect(next?.connections.map((entry) => entry.id)).toEqual(['a', 'c']);
    expect(next?.models.chat).toEqual({ connectionId: 'a', modelId: 'chat' });
    expect(next?.models.nexus).toBeNull();
    expect(next?.recentModels).toEqual([{ connectionId: 'a', modelId: 'chat' }]);
    expect(next?.favoriteModels).toEqual([{ connectionId: 'a', modelId: 'chat' }]);
    expect(next?.chatReasoningEfforts).toEqual({ a: { chat: 'high' } });
    expect(next?.coCreatorReasoningEfforts).toEqual({
      character: { a: { chat: 'medium' } },
      sideChat: {},
      presetAssistant: { a: { chat: 'max' } },
      presetBench: {},
    });
  });

  test('dropping the only connection empties everything', () => {
    const next = dropConnection(settings([connection('a', 'Solo')]), 'a');
    expect(next?.connections).toEqual([]);
    expect(next?.models.chat).toBeNull();
    expect(next?.chatReasoningEfforts).toEqual({});
    expect(next?.coCreatorReasoningEfforts).toEqual(emptyCoCreatorReasoningEfforts());
  });

  test('dropping an opaque connection id prunes only its own preferences, without mutation', () => {
    const current = {
      ...settings([connection('__proto__', 'A'), connection('constructor', 'B')]),
      chatReasoningEfforts: JSON.parse(
        '{"__proto__":{"constructor":"high"},"constructor":{"__proto__":"auto"}}',
      ) as ChatReasoningEfforts,
      coCreatorReasoningEfforts: {
        ...emptyCoCreatorReasoningEfforts(),
        character: JSON.parse(
          '{"__proto__":{"constructor":"low"},"constructor":{"__proto__":"max"}}',
        ) as ChatReasoningEfforts,
      },
    };
    const snapshot = structuredClone(current);
    const next = dropConnection(current, '__proto__');
    expect(next?.chatReasoningEfforts).toEqual(JSON.parse('{"constructor":{"__proto__":"auto"}}'));
    expect(next?.coCreatorReasoningEfforts.character).toEqual(
      JSON.parse('{"constructor":{"__proto__":"max"}}'),
    );
    expect(Object.hasOwn(next!.chatReasoningEfforts, 'constructor')).toBe(true);
    expect(Object.getPrototypeOf(next!.chatReasoningEfforts)).toBe(Object.prototype);
    expect(current).toEqual(snapshot);
  });

  test('an unknown id changes nothing', () => {
    expect(dropConnection(settings(list()), 'zzz')).toBeNull();
  });
});

describe('nextConnectionName', () => {
  test('the first connection takes the bare provider label', () => {
    expect(nextConnectionName([], 'custom')).toBe('OpenAI-compatible');
  });

  test('fills the lowest free slot rather than counting entries', () => {
    const connections = [
      connection('a', 'OpenAI-compatible'),
      connection('c', 'OpenAI-compatible 3'),
    ];
    expect(nextConnectionName(connections, 'custom')).toBe('OpenAI-compatible 2');
  });

  test('a user-chosen name never blocks a slot', () => {
    expect(nextConnectionName([connection('a', 'Groq')], 'custom')).toBe('OpenAI-compatible');
  });
});

describe('sameEndpoint', () => {
  test('same provider and base URL is the same endpoint', () => {
    expect(sameEndpoint(connection('a', 'A'), connection('b', 'B', { baseUrl: 'http://a' }))).toBe(
      true,
    );
  });

  test('trailing slashes and surrounding whitespace are not a move', () => {
    expect(
      sameEndpoint(connection('a', 'A', { baseUrl: 'http://a' }), {
        provider: 'custom',
        baseUrl: '  http://a/  ',
      }),
    ).toBe(true);
  });

  test('a different URL or provider is a different endpoint', () => {
    expect(
      sameEndpoint(connection('a', 'A'), connection('a', 'A', { baseUrl: 'http://elsewhere' })),
    ).toBe(false);
    expect(
      sameEndpoint(connection('a', 'A'), connection('a', 'A', { provider: 'openrouter' })),
    ).toBe(false);
  });
});

describe('reassignGlobalLorebooks', () => {
  function withGlobals(ids: string[]): AppSettings {
    return { ...base(), globalLorebooks: ids };
  }

  test('a rename repoints the selection, keeping order and the rest', () => {
    const next = reassignGlobalLorebooks(withGlobals(['a', 'old', 'b']), 'old', 'new');
    expect(next?.globalLorebooks).toEqual(['a', 'new', 'b']);
  });

  test('a delete drops the entry', () => {
    const next = reassignGlobalLorebooks(withGlobals(['a', 'old', 'b']), 'old', null);
    expect(next?.globalLorebooks).toEqual(['a', 'b']);
  });

  test('nothing referencing the old id means nothing to persist', () => {
    expect(reassignGlobalLorebooks(withGlobals(['a', 'b']), 'old', 'new')).toBeNull();
  });

  test('an absent or malformed selection is left alone', () => {
    expect(reassignGlobalLorebooks(base(), 'old', 'new')).toBeNull();
    expect(
      reassignGlobalLorebooks({ ...base(), globalLorebooks: 'nope' }, 'old', 'new'),
    ).toBeNull();
  });
});

describe('getSettings on disk', () => {
  afterEach(() => {
    setDataDir(DEFAULT_DATA_DIR);
    resetSettingsCache();
  });

  test('recentPersonaIds is deduplicated, trimmed, and capped at MAX_RECENT_PERSONAS on read', () => {
    const dir = mkdtempSync(join(tmpdir(), 'wc-settings-read-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      const many = Array.from({ length: MAX_RECENT_PERSONAS + 4 }, (_, i) => `p${i}`);
      writeFileSync(
        join(dir, 'settings.json'),
        JSON.stringify({
          recentPersonaIds: ['  p0  ', ...many, 'p0', '', 42, null, { id: 'bad' }],
        }),
      );

      const settings = getSettings();
      expect(settings.recentPersonaIds).toEqual(many.slice(0, MAX_RECENT_PERSONAS));
      expect(settings.recentPersonaIds).toHaveLength(MAX_RECENT_PERSONAS);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('a missing or non-array recentPersonaIds on disk defaults to an empty list', () => {
    const dir = mkdtempSync(join(tmpdir(), 'wc-settings-read-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      writeFileSync(
        join(dir, 'settings.json'),
        JSON.stringify({ recentPersonaIds: 'not-an-array' }),
      );

      expect(getSettings().recentPersonaIds).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('a missing or malformed settingsRevision reads as zero and writes take the next number', () => {
    const dir = mkdtempSync(join(tmpdir(), 'wc-settings-read-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      writeFileSync(join(dir, 'settings.json'), JSON.stringify({ settingsRevision: 'many' }));
      expect(getSettings().settingsRevision).toBe(0);
      expect(saveSettings({ streamingFps: 20 }).settingsRevision).toBe(1);
      expect(saveSettings({ streamingFps: 25 }).settingsRevision).toBe(2);
      resetSettingsCache();
      expect(getSettings().settingsRevision).toBe(2);
      expect(JSON.parse(readFileSync(join(dir, 'settings.json'), 'utf8')).settingsRevision).toBe(2);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('background effect settings default when absent and normalise when malformed', () => {
    const dir = mkdtempSync(join(tmpdir(), 'wc-settings-read-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      writeFileSync(join(dir, 'settings.json'), JSON.stringify({}));

      const fresh = getSettings();
      expect(fresh.backgroundEffectEnabled).toBe(true);
      expect(fresh.backgroundEffects).toEqual({});
      expect(fresh.backgroundEffectLayer).toBe('behind');

      writeFileSync(
        join(dir, 'settings.json'),
        JSON.stringify({
          backgroundEffectEnabled: 'yes',
          backgroundEffects: 'not-a-map',
          backgroundEffectLayer: 'above',
        }),
      );
      resetSettingsCache();
      expect(getSettings().backgroundEffectEnabled).toBe(true);
      expect(getSettings().backgroundEffects).toEqual({});
      expect(getSettings().backgroundEffectLayer).toBe('behind');

      writeFileSync(
        join(dir, 'settings.json'),
        JSON.stringify({
          backgroundEffectEnabled: false,
          backgroundEffects: { 'builtin:x': 'rain', Bad: 7, '': 'snow' },
          backgroundEffectLayer: 'front',
        }),
      );
      resetSettingsCache();
      const settings = getSettings();
      expect(settings.backgroundEffectEnabled).toBe(false);
      expect(settings.backgroundEffects).toEqual({ 'builtin:x': 'rain' });
      expect(settings.backgroundEffectLayer).toBe('front');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('chat reasoning preferences on disk', () => {
  test('partial updates, explicit auto and resets persist across a settings-cache restart', () => {
    const original = PATHS.root;
    const dir = mkdtempSync(join(tmpdir(), 'wc-reasoning-settings-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      writeFileSync(
        PATHS.settings,
        JSON.stringify({
          connections: [connection('a', 'A'), connection('b', 'B')],
          futureSetting: { preserved: true },
        }),
      );
      expect(getSettings().chatReasoningEfforts).toEqual({});
      saveSettings({ chatReasoningEfforts: { a: { ' m ': 'high' }, b: { m: 'auto' } } });
      saveSettings({ chatReasoningEfforts: { a: { other: 'min' } } });
      resetSettingsCache();
      expect(getSettings().chatReasoningEfforts).toEqual({
        a: { m: 'high', other: 'min' },
        b: { m: 'auto' },
      });
      expect(getSettings().futureSetting).toEqual({ preserved: true });
      expect(JSON.parse(readFileSync(PATHS.settings, 'utf8')).chatReasoningEfforts).toEqual(
        getSettings().chatReasoningEfforts,
      );

      saveSettings({ chatReasoningEfforts: { a: { m: null } } });
      resetSettingsCache();
      expect(getSettings().chatReasoningEfforts).toEqual({
        a: { other: 'min' },
        b: { m: 'auto' },
      });
      deleteConnectionEntry('a');
      resetSettingsCache();
      expect(getSettings().chatReasoningEfforts).toEqual({ b: { m: 'auto' } });
      expect(JSON.parse(readFileSync(PATHS.settings, 'utf8')).chatReasoningEfforts).toEqual({
        b: { m: 'auto' },
      });
      expect(getSettings().futureSetting).toEqual({ preserved: true });
    } finally {
      setDataDir(original);
      resetSettingsCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('reads drop dead connections and invalid leaves while preserving opaque ids', () => {
    const original = PATHS.root;
    const dir = mkdtempSync(join(tmpdir(), 'wc-reasoning-settings-read-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      const chatReasoningEfforts = JSON.parse(
        '{"__proto__":{" constructor ":"auto","bad":"invalid"},"constructor":{"__proto__":"max"},"a":{"good":"low","reset":null},"dead":{"m":"high"},"b":[]}',
      );
      writeFileSync(
        PATHS.settings,
        JSON.stringify({
          connections: [
            connection('__proto__', 'A'),
            connection('constructor', 'B'),
            connection('a', 'C'),
            connection('b', 'D'),
          ],
          chatReasoningEfforts,
        }),
      );
      const settings = getSettings();
      expect(settings.chatReasoningEfforts).toEqual(
        JSON.parse(
          '{"__proto__":{"constructor":"auto"},"constructor":{"__proto__":"max"},"a":{"good":"low"}}',
        ),
      );
      expect(JSON.stringify(settings.chatReasoningEfforts)).toBe(
        '{"__proto__":{"constructor":"auto"},"constructor":{"__proto__":"max"},"a":{"good":"low"}}',
      );
      expect(Object.hasOwn(settings.chatReasoningEfforts, '__proto__')).toBe(true);
      expect(Object.getPrototypeOf(settings.chatReasoningEfforts)).toBe(Object.prototype);
      const next = saveSettings({
        chatReasoningEfforts: JSON.parse('{"__proto__":{"constructor":null}}'),
      });
      expect(Object.hasOwn(next.chatReasoningEfforts, '__proto__')).toBe(false);
      resetSettingsCache();
      expect(getSettings().chatReasoningEfforts).toEqual(next.chatReasoningEfforts);
    } finally {
      setDataDir(original);
      resetSettingsCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test('absent and malformed stored maps default to empty', () => {
    const original = PATHS.root;
    const dir = mkdtempSync(join(tmpdir(), 'wc-reasoning-settings-default-'));
    try {
      setDataDir(dir);
      for (const chatReasoningEfforts of [undefined, null, [], 'low', { default: null }]) {
        writeFileSync(PATHS.settings, JSON.stringify({ chatReasoningEfforts }));
        resetSettingsCache();
        expect(getSettings().chatReasoningEfforts).toEqual({});
      }
    } finally {
      setDataDir(original);
      resetSettingsCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('Co-Creator reasoning preferences on disk', () => {
  test('persist independently across targets, restart, and connection deletion', () => {
    const original = PATHS.root;
    const dir = mkdtempSync(join(tmpdir(), 'wc-cocreator-reasoning-settings-'));
    try {
      setDataDir(dir);
      resetSettingsCache();
      writeFileSync(
        PATHS.settings,
        JSON.stringify({
          connections: [connection('a', 'A'), connection('b', 'B')],
        }),
      );
      expect(getSettings().coCreatorReasoningEfforts).toEqual(emptyCoCreatorReasoningEfforts());
      saveSettings({
        coCreatorReasoningEfforts: {
          character: { a: { ' m ': 'high' } },
          presetAssistant: { a: { m: 'medium' } },
          presetBench: { b: { m: 'auto' } },
        },
      });
      resetSettingsCache();
      expect(getSettings().coCreatorReasoningEfforts).toEqual({
        character: { a: { m: 'high' } },
        sideChat: {},
        presetAssistant: { a: { m: 'medium' } },
        presetBench: { b: { m: 'auto' } },
      });
      deleteConnectionEntry('a');
      resetSettingsCache();
      expect(getSettings().coCreatorReasoningEfforts).toEqual({
        character: {},
        sideChat: {},
        presetAssistant: {},
        presetBench: { b: { m: 'auto' } },
      });
    } finally {
      setDataDir(original);
      resetSettingsCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('TokenTrail recording defaults', () => {
  test('absent defaults on and explicit false survives a read', () => {
    const original = PATHS.root;
    const dir = mkdtempSync(join(tmpdir(), 'wc-tokentrail-default-'));
    try {
      setDataDir(dir);
      for (const [stored, expected] of [
        [{}, true],
        [{ usageLog: false }, false],
        [{ usageLog: true }, true],
        [{ usageLog: 'yes' }, false],
      ] as const) {
        writeFileSync(PATHS.settings, JSON.stringify(stored));
        resetSettingsCache();
        expect(getSettings().usageLog).toBe(expected);
      }
    } finally {
      setDataDir(original);
      resetSettingsCache();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
