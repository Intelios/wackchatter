/**
 * Application settings.
 *
 * These are ours and deliberately not portable — a preset carries prompts and samplers,
 * this file carries which server you are talking to. Keeping them apart means importing
 * someone else's preset cannot silently repoint your endpoint, and exporting yours cannot
 * leak it.
 *
 * A preset's own connection keys (custom_url, openrouter_model, chat_completion_source)
 * still round-trip untouched via the Preset index signature; they are simply never read.
 */

import { existsSync, readFileSync } from 'node:fs';
import { normalizeSideDefaults } from '../../shared/cocreator/sideChat.ts';
import {
  DEFAULT_SINGLE_COMPOSER_LAYOUT,
  normalizeComposerLayout,
} from '../../shared/composer/layout.ts';
import {
  mergeChatReasoningEfforts,
  mergeCoCreatorReasoningEfforts,
  normalizeChatReasoningEfforts,
  normalizeCoCreatorReasoningEfforts,
} from '../../shared/models/reasoning.ts';
import {
  type ModelSlots,
  normalizeFavoriteModels,
  normalizeModelRef,
  normalizeModelSlots,
  normalizePickerGroups,
  normalizeRecentModels,
} from '../../shared/models/slots.ts';
import { normalizeNexusSettings } from '../../shared/nexus/settings.ts';
import { normalizeBase } from '../../shared/providers/request.ts';
import type { Connection, ConnectionSettings, ProviderId } from '../../shared/providers/types.ts';
import { DEFAULT_CONNECTION, isProviderId, PROVIDERS } from '../../shared/providers/types.ts';
import { normalizeRegexScript } from '../../shared/regex/io.ts';
import type { ArenaProbe, ArenaSettings, Contender } from '../../shared/types/arena.ts';
import { ARENA_MAX_COLUMNS, ARENA_MIN_COLUMNS, DEFAULT_ARENA } from '../../shared/types/arena.ts';
import type { ExampleFields, ExampleSet } from '../../shared/types/cocreator.ts';
import { DEFAULT_EXAMPLE_FIELDS } from '../../shared/types/cocreator.ts';
import type { RegexScript } from '../../shared/types/regex.ts';
import type {
  AppSettings,
  CoCreatorSettings,
  DialogueColorOverride,
  DialogueColorSettings,
  GuidanceSettings,
  MemoryMode,
  QuickCommand,
  SettingsPatch,
  SummarySettings,
} from '../../shared/types/settings.ts';
import {
  CHARACTER_RATING_MAX,
  CHARACTER_RATING_MIN,
  DEFAULT_COCREATOR,
  DEFAULT_DIALOGUE_COLORS,
  DEFAULT_GUIDANCE,
  DEFAULT_SETTINGS,
  DEFAULT_SUMMARY,
  isMemoryMode,
  LEGACY_SUMMARY_PROMPT,
  LEGACY_SUMMARY_WORDS,
  MAX_RECENT_PERSONAS,
} from '../../shared/types/settings.ts';
import type { WorldInfoSettings } from '../../shared/types/worldinfo.ts';
import { DEFAULT_WI_SETTINGS } from '../../shared/types/worldinfo.ts';
import { atomicWriteSync } from './fs.ts';
import { PATHS } from './paths.ts';

export type { AppSettings };

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

function normalizeVariables(value: unknown): AppSettings['variables'] {
  if (!isRecord(value)) return {};

  return Object.fromEntries(
    Object.entries(value).filter(
      (entry): entry is [string, string | number] =>
        typeof entry[1] === 'string' || (typeof entry[1] === 'number' && Number.isFinite(entry[1])),
    ),
  );
}

/**
 * Coerce one stored connection entry into a valid one, falling back field by field.
 * Returns null for entries that cannot identify a connection — without a usable id the
 * key store and the selection cannot address it.
 */
function normalizeConnectionEntry(value: unknown): Connection | null {
  if (!isRecord(value)) return null;

  const id = typeof value.id === 'string' && value.id.trim() ? value.id.trim() : null;
  if (!id) return null;

  const provider = isProviderId(value.provider) ? value.provider : DEFAULT_CONNECTION.provider;
  const baseUrl =
    typeof value.baseUrl === 'string' && value.baseUrl.trim()
      ? value.baseUrl.trim()
      : PROVIDERS[provider].defaultBaseUrl;

  const connection: Connection = {
    id,
    name:
      typeof value.name === 'string' && value.name.trim()
        ? value.name.trim()
        : PROVIDERS[provider].label,
    provider,
    baseUrl,
    showReasoning: value.showReasoning !== false,
  };

  if (isRecord(value.routing)) connection.routing = value.routing as ConnectionSettings['routing'];
  if (isRecord(value.headers)) {
    // Non-string values are editor accidents, not headers; keep only what fetch will
    // actually accept so one junk entry cannot sink the whole request.
    const headers: Record<string, string> = {};
    for (const [name, headerValue] of Object.entries(value.headers)) {
      if (typeof headerValue === 'string') headers[name] = headerValue;
    }
    connection.headers = headers;
  }
  // Kept either way: unset means the endpoint's default (`reportsUsage`), so switching it
  // off on an endpoint that reports by default has to be remembered as a choice.
  if (typeof value.reportUsage === 'boolean') connection.reportUsage = value.reportUsage;

  return connection;
}

/** Coerce a stored connection list. Entries without a usable id are dropped. */
function normalizeConnections(value: unknown): Connection[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const connections: Connection[] = [];
  for (const entry of value) {
    const connection = normalizeConnectionEntry(entry);
    // A duplicate id would let one connection read the other's key; first one wins.
    if (!connection || seen.has(connection.id)) continue;
    seen.add(connection.id);
    connections.push(connection);
  }
  return connections;
}

/**
 * Coerce stored World Info settings, field by field.
 *
 * A settings file written before this key existed has no `worldInfo` at all, and a client
 * may legitimately send a single field, so every field falls back to its default
 * independently rather than the object falling back as a whole.
 */
function normalizeWorldInfo(value: unknown): WorldInfoSettings {
  const stored = isRecord(value) ? value : {};
  const pick = <K extends keyof WorldInfoSettings>(key: K): WorldInfoSettings[K] => {
    const candidate = stored[key as string];
    return typeof candidate === typeof DEFAULT_WI_SETTINGS[key]
      ? (candidate as WorldInfoSettings[K])
      : DEFAULT_WI_SETTINGS[key];
  };

  return {
    depth: pick('depth'),
    budget: pick('budget'),
    budgetCap: pick('budgetCap'),
    recursive: pick('recursive'),
    maxRecursionSteps: pick('maxRecursionSteps'),
    caseSensitive: pick('caseSensitive'),
    matchWholeWords: pick('matchWholeWords'),
    minActivations: pick('minActivations'),
  };
}

const INJECTION_ROLES = ['system', 'user', 'assistant'] as const;

function normalizeRole(
  value: unknown,
  fallback: GuidanceSettings['role'],
): GuidanceSettings['role'] {
  return INJECTION_ROLES.includes(value as GuidanceSettings['role'])
    ? (value as GuidanceSettings['role'])
    : fallback;
}

/**
 * Coerce stored Guided Generations settings, field by field, like `normalizeWorldInfo`.
 *
 * The roles cannot go through the same typeof comparison the numbers do: both sides are
 * `string`, so any word at all would pass and the bad role would only surface as a 400
 * from the provider, with nothing pointing back at this file.
 */
function normalizeGuidance(value: unknown): GuidanceSettings {
  const stored = isRecord(value) ? value : {};
  const number = (key: 'depth' | 'guideDepth'): number => {
    const candidate = stored[key];
    return typeof candidate === 'number' && Number.isFinite(candidate)
      ? candidate
      : DEFAULT_GUIDANCE[key];
  };

  return {
    template: typeof stored.template === 'string' ? stored.template : DEFAULT_GUIDANCE.template,
    depth: number('depth'),
    role: normalizeRole(stored.role, DEFAULT_GUIDANCE.role),
    guideDepth: number('guideDepth'),
    guideRole: normalizeRole(stored.guideRole, DEFAULT_GUIDANCE.guideRole),
  };
}

const SUMMARY_POSITIONS: SummarySettings['position'][] = [
  'none',
  'beforeMain',
  'afterMain',
  'atDepth',
];

/** Coerce summary preferences. */
function normalizeSummary(value: unknown): SummarySettings {
  const stored = isRecord(value) ? value : {};
  // Still holding 2.x's one-line default means it was never customised: take the new one.
  const legacyPrompt = stored.prompt === LEGACY_SUMMARY_PROMPT;
  const number = (key: string, fallback: number, min: number, max: number, step = 0) => {
    const raw = stored[key];
    if (typeof raw !== 'number' || !Number.isFinite(raw)) return fallback;
    const stepped = step ? Math.round(raw / step) * step : raw;
    return Math.min(max, Math.max(min, stepped));
  };
  const targetWords =
    legacyPrompt && stored.targetWords === LEGACY_SUMMARY_WORDS
      ? DEFAULT_SUMMARY.targetWords
      : number('targetWords', DEFAULT_SUMMARY.targetWords, 25, 3000, 25);

  return {
    prompt:
      typeof stored.prompt === 'string' && !legacyPrompt ? stored.prompt : DEFAULT_SUMMARY.prompt,
    targetWords,
    temperature: number('temperature', DEFAULT_SUMMARY.temperature, 0, 2),
    topP: number('topP', DEFAULT_SUMMARY.topP, 0, 1),
    auto: typeof stored.auto === 'boolean' ? stored.auto : DEFAULT_SUMMARY.auto,
    autoAfter: Math.round(number('autoAfter', DEFAULT_SUMMARY.autoAfter, 1, 10_000)),
    hideCovered:
      typeof stored.hideCovered === 'boolean' ? stored.hideCovered : DEFAULT_SUMMARY.hideCovered,
    keepMessages: Math.round(number('keepMessages', DEFAULT_SUMMARY.keepMessages, 0, 100_000)),
    template: typeof stored.template === 'string' ? stored.template : DEFAULT_SUMMARY.template,
    position: SUMMARY_POSITIONS.includes(stored.position as SummarySettings['position'])
      ? (stored.position as SummarySettings['position'])
      : DEFAULT_SUMMARY.position,
    depth: Math.floor(number('depth', DEFAULT_SUMMARY.depth, 0, 10000)),
    role: normalizeRole(stored.role, DEFAULT_SUMMARY.role),
  };
}

/** Coerce the memory feature selector. Anything unrecognised falls back to the summary. */
function normalizeMemoryMode(value: unknown): MemoryMode {
  return isMemoryMode(value) ? value : 'classic';
}

/**
 * Coerce a stored example-set list.
 *
 * Entries without a usable id are dropped — the persona rule: the id is what edits and
 * deletes address, and a duplicate id would let one set shadow another.
 */
function normalizeExampleSets(value: unknown): ExampleSet[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const sets: ExampleSet[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);

    const name = typeof entry.name === 'string' ? entry.name : '';
    const cards = Array.isArray(entry.cards)
      ? entry.cards.filter((c): c is string => typeof c === 'string' && Boolean(c.trim()))
      : [];

    const storedFields = isRecord(entry.fields) ? entry.fields : {};
    const fields = { ...DEFAULT_EXAMPLE_FIELDS } as ExampleFields;
    for (const key of Object.keys(DEFAULT_EXAMPLE_FIELDS) as (keyof ExampleFields)[]) {
      if (typeof storedFields[key] === 'boolean') fields[key] = storedFields[key];
    }

    sets.push({ id, name, cards, fields });
  }
  return sets;
}

/**
 * Coerce Co-Creator preferences.
 *
 * `presetId` is deliberately NOT validated against anything here: presets are files, not
 * settings, so the server would have to read the directory to check. A dangling id falls
 * back to the active preset on the client, which is the same outcome with less coupling.
 */
function normalizeCoCreator(value: unknown): CoCreatorSettings {
  const stored = isRecord(value) ? value : {};

  const storedFields = isRecord(stored.exampleFields) ? stored.exampleFields : {};
  const exampleFields = { ...DEFAULT_EXAMPLE_FIELDS } as ExampleFields;
  for (const key of Object.keys(DEFAULT_EXAMPLE_FIELDS) as (keyof ExampleFields)[]) {
    if (typeof storedFields[key] === 'boolean') exampleFields[key] = storedFields[key];
  }

  const exampleSets = normalizeExampleSets(stored.exampleSets);

  return {
    sideChat: normalizeSideDefaults(stored.sideChat),
    presetId: typeof stored.presetId === 'string' && stored.presetId ? stored.presetId : null,
    systemPrompt:
      typeof stored.systemPrompt === 'string' && stored.systemPrompt.trim()
        ? stored.systemPrompt
        : DEFAULT_COCREATOR.systemPrompt,
    analysisPrompt:
      typeof stored.analysisPrompt === 'string' && stored.analysisPrompt.trim()
        ? stored.analysisPrompt
        : DEFAULT_COCREATOR.analysisPrompt,
    exampleFields,
    exampleSets,
    quickCommands: normalizeQuickCommands(stored.quickCommands),
    streaming:
      typeof stored.streaming === 'boolean' ? stored.streaming : DEFAULT_COCREATOR.streaming,
  };
}

const HEX_COLOR = /^#[0-9a-f]{6}$/i;

function normalizeDialogueColorMap(value: unknown): Record<string, DialogueColorOverride> {
  if (!isRecord(value)) return {};

  const entries: Array<[string, DialogueColorOverride]> = [];
  for (const [id, candidate] of Object.entries(value)) {
    if (!id) continue;
    if (candidate === null) entries.push([id, null]);
    else if (typeof candidate === 'string' && HEX_COLOR.test(candidate)) {
      entries.push([id, candidate.toLowerCase()]);
    } else if (
      isRecord(candidate) &&
      (candidate.aura === 'single' || candidate.aura === 'gradient') &&
      (candidate.dialogue === 'solid' ||
        candidate.dialogue === 'gradient' ||
        candidate.dialogue === 'off')
    ) {
      const treatment = { aura: candidate.aura, dialogue: candidate.dialogue } as const;
      if (candidate.source === 'portrait') {
        entries.push([id, { source: 'portrait', ...treatment }]);
      } else if (
        candidate.source === 'custom' &&
        Array.isArray(candidate.colors) &&
        candidate.colors.length >= 1 &&
        candidate.colors.length <= 3 &&
        candidate.colors.every((color) => typeof color === 'string' && HEX_COLOR.test(color))
      ) {
        entries.push([
          id,
          {
            source: 'custom',
            colors: candidate.colors.map((color: string) => color.toLowerCase()),
            ...treatment,
          },
        ]);
      }
    }
  }
  return Object.fromEntries(entries);
}

/**
 * Coerce the contender pool, on the same terms as quick commands: an entry with no usable
 * id is dropped, because the id is what edits, deletes and — crucially — recorded rounds
 * address.
 *
 * A contender whose connection has since been deleted is deliberately KEPT, model and all
 * (`normalizeModelRef` without the connection list). It is unusable, not invalid, and its
 * rounds still name it; dropping it here would quietly rewrite the leaderboard's labels the
 * moment someone tidied their connection list. The panel shows it disabled with a reason.
 */
function normalizeContenders(value: unknown): Contender[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const contenders: Contender[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);
    contenders.push({
      id,
      name: typeof entry.name === 'string' ? entry.name : '',
      model: normalizeModelRef(entry.model),
      // Opt-out rather than opt-in: a contender you took the trouble to add is one you
      // meant to benchmark.
      enabled: entry.enabled !== false,
    });
  }
  return contenders;
}

function normalizeProbes(value: unknown): ArenaProbe[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const probes: ArenaProbe[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const text = typeof entry.text === 'string' ? entry.text : '';
    probes.push(entry.enabled === false ? { id, text, enabled: false } : { id, text });
  }
  return probes;
}

/** Card filenames. Deduplicated; empty entries dropped. An empty pool means every card. */
function normalizeCardPool(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const seen = new Set<string>();
  for (const entry of value) {
    if (typeof entry === 'string' && entry.trim()) seen.add(entry.trim());
  }
  return [...seen];
}

function normalizeArena(value: unknown): ArenaSettings {
  if (!isRecord(value)) {
    return { ...DEFAULT_ARENA, contenders: [], cardPool: [], probes: [] };
  }

  const columns = Number(value.columns);
  return {
    contenders: normalizeContenders(value.contenders),
    cardPool: normalizeCardPool(value.cardPool),
    probes: normalizeProbes(value.probes),
    presetId: typeof value.presetId === 'string' && value.presetId ? value.presetId : null,
    personaId: typeof value.personaId === 'string' && value.personaId ? value.personaId : null,
    // Clamped rather than rejected: a hand-edited 9 is a preference expressed badly, and
    // four columns is the answer closest to what it asked for.
    columns: Number.isFinite(columns)
      ? Math.min(ARENA_MAX_COLUMNS, Math.max(ARENA_MIN_COLUMNS, Math.round(columns)))
      : DEFAULT_ARENA.columns,
    holdBlindUntilComplete: value.holdBlindUntilComplete !== false,
    mergedContenders: normalizeMergedContenders(value.mergedContenders),
  };
}

function normalizeDialogueColors(value: unknown): DialogueColorSettings {
  const stored = isRecord(value) ? value : {};
  return {
    enabled: typeof stored.enabled === 'boolean' ? stored.enabled : DEFAULT_DIALOGUE_COLORS.enabled,
    characters: normalizeDialogueColorMap(stored.characters),
    personas: normalizeDialogueColorMap(stored.personas),
  };
}

/**
 * Coerce a stored rating map. A rating is an integer in [1, 5]; everything else is dropped
 * so a hand-edited settings file (or a stale build's value) cannot surface as a UI bug.
 * Keyed by the avatar filename, the same identity the dialogue colours use.
 */
function normalizeCharacterRatings(value: unknown): Record<string, number> {
  if (!isRecord(value)) return {};

  const entries: Array<[string, number]> = [];
  for (const [avatar, candidate] of Object.entries(value)) {
    if (!avatar) continue;
    if (
      typeof candidate === 'number' &&
      Number.isInteger(candidate) &&
      candidate >= CHARACTER_RATING_MIN &&
      candidate <= CHARACTER_RATING_MAX
    ) {
      entries.push([avatar, candidate]);
    }
  }
  return Object.fromEntries(entries);
}

/**
 * Coerce the stored face-strip crops: finite numbers clamped to 0–100, one decimal. Keyed by
 * the avatar filename like the ratings; anything else is dropped rather than shown wrong.
 */
function normalizeCharacterCrops(value: unknown): Record<string, number> {
  if (!isRecord(value)) return {};
  const entries: Array<[string, number]> = [];
  for (const [avatar, candidate] of Object.entries(value)) {
    if (!avatar || typeof candidate !== 'number' || !Number.isFinite(candidate)) continue;
    entries.push([avatar, Math.round(Math.min(100, Math.max(0, candidate)) * 10) / 10]);
  }
  return Object.fromEntries(entries);
}

/**
 * Coerce the stored background→effect pairing map. Only string→string entries survive;
 * the client's effect catalog is the authority on ids, so an id it no longer knows is kept
 * here and degrades to "no effect" at render — the deleted-upload rule for pairings.
 */
function normalizeBackgroundEffects(value: unknown): Record<string, string> {
  if (!isRecord(value)) return {};

  const entries: Array<[string, string]> = [];
  for (const [background, candidate] of Object.entries(value)) {
    if (!background || typeof candidate !== 'string' || !candidate) continue;
    entries.push([background, candidate]);
  }
  return Object.fromEntries(entries);
}

/**
 * Coerce the contender merge map. String→string, self-references dropped: an entry pointing
 * at itself is not a merge and would only make the Pool's own "already merged" checks lie.
 *
 * A target id that is not in the pool is deliberately KEPT, on the same terms as a contender
 * whose connection was deleted — it is unresolvable, not invalid. The rounds still name it,
 * and the pool row that was folded away is exactly the one you are likely to remove; the
 * `merges.ts` reader treats a missing target as "not merged" for display, so a kept link is
 * inert rather than wrong, and re-adding the target restores the merge untouched.
 */
function normalizeMergedContenders(value: unknown): Record<string, string> {
  if (!isRecord(value)) return {};

  const entries: Array<[string, string]> = [];
  for (const [id, target] of Object.entries(value)) {
    if (!id || typeof target !== 'string' || !target || target === id) continue;
    entries.push([id, target]);
  }
  return Object.fromEntries(entries);
}

/** Coerce the app-wide list of tags hidden from character-list chips. */
function normalizeHiddenTags(value: unknown): string[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const tags: string[] = [];
  for (const candidate of value) {
    if (typeof candidate !== 'string') continue;
    const tag = candidate.trim();
    const key = tag.toLowerCase();
    if (!tag || seen.has(key)) continue;
    seen.add(key);
    tags.push(tag);
  }
  return tags;
}

/**
 * Coerce the recently-used persona list: strings only, deduplicated, newest first, capped.
 *
 * Normalised rather than carried wholesale like `collapsedCharacterFolders`, for two
 * reasons. The cap has to be enforced somewhere the client cannot skip, since the list is
 * appended to on every switch and nothing else prunes it. And a malformed body — `null`, or
 * a list of objects — must not reach the client, where this array is mapped over to build
 * the switcher. Unlike `quickCommands` there is nothing to protect from loss: the list is a
 * convenience, and the worst an empty one costs is a search.
 */
function normalizeRecentPersonaIds(value: unknown): string[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const ids: string[] = [];
  for (const candidate of value) {
    if (typeof candidate !== 'string') continue;
    const id = candidate.trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    ids.push(id);
    if (ids.length >= MAX_RECENT_PERSONAS) break;
  }
  return ids;
}

/**
 * Coerce a stored quick-command list. Entries without a usable id are dropped — the id is
 * what edits and deletes address, and a duplicate id would let one command shadow another.
 */
function normalizeQuickCommands(value: unknown): QuickCommand[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const commands: QuickCommand[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);
    commands.push({
      id,
      name: typeof entry.name === 'string' ? entry.name : '',
      text: typeof entry.text === 'string' ? entry.text : '',
    });
  }
  return commands;
}

function normalizeComposerLayouts(
  value: unknown,
  current?: AppSettings['composerLayouts'],
  commands: QuickCommand[] = [],
): AppSettings['composerLayouts'] {
  const stored = isRecord(value) ? value : {};
  const quickIds = new Set(commands.map((command) => command.id));
  return {
    single: normalizeComposerLayout(
      stored.single,
      current?.single ?? DEFAULT_SINGLE_COMPOSER_LAYOUT,
      quickIds,
    ),
  };
}

/**
 * Coerce a stored regex-script list, on the same terms as quick commands: an entry with no
 * usable id is dropped, because the id is what edits, deletes and reorders address.
 *
 * Everything else is coerced rather than rejected. `normalizeRegexScript` is shared with the
 * client's importer on purpose — a trust boundary and an import path that disagreed about
 * what a valid script is would be a bug nobody could see from either side.
 */
function normalizeRegexScripts(value: unknown): RegexScript[] {
  if (!Array.isArray(value)) return [];

  const seen = new Set<string>();
  const scripts: RegexScript[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) continue;
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : null;
    if (!id || seen.has(id)) continue;
    seen.add(id);
    scripts.push(normalizeRegexScript(entry, id));
  }
  return scripts;
}

function normalizeSettingsRevision(value: unknown): number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : 0;
}

let cache: AppSettings | null = null;

export function getSettings(): AppSettings {
  if (cache) return cache;

  let stored: Record<string, unknown> = {};
  if (existsSync(PATHS.settings)) {
    try {
      const parsed = JSON.parse(readFileSync(PATHS.settings, 'utf8')) as unknown;
      if (isRecord(parsed)) stored = parsed;
    } catch {
      console.error('[wackchatter] settings.json is unreadable — using defaults.');
    }
  }

  // A missing list gets the seeded default connection; an explicitly empty list is the
  // user having deleted them all, and stays empty.
  const connections =
    stored.connections === undefined
      ? DEFAULT_SETTINGS.connections.map((connection) => ({ ...connection }))
      : normalizeConnections(stored.connections);

  const quickCommands = normalizeQuickCommands(stored.quickCommands);
  cache = {
    ...DEFAULT_SETTINGS,
    ...stored,
    settingsRevision: normalizeSettingsRevision(stored.settingsRevision),
    connections,
    models: normalizeModelSlots(stored.models, connections),
    chatReasoningEfforts: normalizeChatReasoningEfforts(stored.chatReasoningEfforts, connections),
    coCreatorReasoningEfforts: normalizeCoCreatorReasoningEfforts(
      stored.coCreatorReasoningEfforts,
      connections,
    ),
    recentModels: normalizeRecentModels(stored.recentModels, connections),
    favoriteModels: normalizeFavoriteModels(stored.favoriteModels, connections),
    modelPickerGroups: normalizePickerGroups(stored.modelPickerGroups),
    worldInfo: normalizeWorldInfo(stored.worldInfo),
    variables: normalizeVariables(stored.variables),
    guidance: normalizeGuidance(stored.guidance),
    summary: normalizeSummary(stored.summary),
    memoryMode: normalizeMemoryMode(stored.memoryMode),
    nexus: normalizeNexusSettings(stored.nexus),
    coCreator: normalizeCoCreator(stored.coCreator),
    arena: normalizeArena(stored.arena),
    dialogueColors: normalizeDialogueColors(stored.dialogueColors),
    characterRatings: normalizeCharacterRatings(stored.characterRatings),
    characterCrops: normalizeCharacterCrops(stored.characterCrops),
    backgroundEffectEnabled:
      typeof stored.backgroundEffectEnabled === 'boolean'
        ? stored.backgroundEffectEnabled
        : DEFAULT_SETTINGS.backgroundEffectEnabled,
    backgroundEffects: normalizeBackgroundEffects(stored.backgroundEffects),
    // Pinned rather than spread, because this one gates a write outside the library: a
    // hand-edited `"usageLog": "yes"` must not read as consent.
    usageLog: stored.usageLog === undefined ? true : stored.usageLog === true,
    lastBackupAt: normalizeTimestamp(stored.lastBackupAt),
    // Pinned to the two legal values, the `characterListSort` shape: anything else is a
    // stale or hand-edited file, and behind is the default.
    backgroundEffectLayer: stored.backgroundEffectLayer === 'front' ? 'front' : 'behind',
    characterListSort: stored.characterListSort === 'rating' ? 'rating' : 'name',
    hiddenTags: normalizeHiddenTags(stored.hiddenTags),
    quickCommands,
    composerLayouts: normalizeComposerLayouts(stored.composerLayouts, undefined, quickCommands),
    recentPersonaIds: normalizeRecentPersonaIds(stored.recentPersonaIds),
    // Pinned to the two legal values, the same shape as `characterListSort` above: anything
    // else is a stale or hand-edited file, and rows are the safe default.
    personaListDensity: stored.personaListDensity === 'gallery' ? 'gallery' : 'list',
    regexScripts: normalizeRegexScripts(stored.regexScripts),
  };

  return cache;
}

/**
 * Apply a partial update. Pure, so the merge rules are testable without a filesystem.
 *
 * `worldInfo`, `guidance` and `models` merge FIELD-WISE. A shallow spread would drop every field
 * the patch didn't mention, so a client changing only the scan depth would silently
 * reset the budget and every match setting along with it. `chatReasoningEfforts` merges
 * both connection and model keys; only a null model leaf resets a preference.
 *
 * `connections` is PINNED: the list mutates only through `addConnection`,
 * `patchConnectionEntry` and `deleteConnectionEntry` — the per-connection endpoints.
 * A wholesale array from a client would let a stale tab (or a malformed body like
 * `{"connections": null}`) delete every connection, and the key pruning that follows a
 * deletion would make that irreversible. This is the character-book rule.
 */
export function mergeSettings(current: AppSettings, patch: SettingsPatch): AppSettings {
  const quickCommands = Array.isArray(patch.quickCommands)
    ? normalizeQuickCommands(patch.quickCommands)
    : current.quickCommands;
  return {
    ...current,
    ...patch,
    // The server's write counter, never a patch's: a stale tab must not be able to send
    // later responses backwards on another client.
    settingsRevision: current.settingsRevision,
    connections: current.connections,
    // Field-wise, so picking one slot's model can never reset another's.
    models: isRecord(patch.models)
      ? normalizeModelSlots({ ...current.models, ...patch.models }, current.connections)
      : current.models,
    chatReasoningEfforts: mergeChatReasoningEfforts(
      current.chatReasoningEfforts,
      patch.chatReasoningEfforts,
      current.connections,
    ),
    coCreatorReasoningEfforts: mergeCoCreatorReasoningEfforts(
      current.coCreatorReasoningEfforts,
      patch.coCreatorReasoningEfforts,
      current.connections,
    ),
    // Capped here as well as on read — the recentPersonaIds rule.
    recentModels: Array.isArray(patch.recentModels)
      ? normalizeRecentModels(patch.recentModels, current.connections)
      : current.recentModels,
    favoriteModels: Array.isArray(patch.favoriteModels)
      ? normalizeFavoriteModels(patch.favoriteModels, current.connections)
      : current.favoriteModels,
    modelPickerGroups:
      patch.modelPickerGroups === undefined
        ? current.modelPickerGroups
        : normalizePickerGroups(patch.modelPickerGroups),
    worldInfo: patch.worldInfo
      ? normalizeWorldInfo({ ...current.worldInfo, ...patch.worldInfo })
      : current.worldInfo,
    variables: patch.variables ? normalizeVariables(patch.variables) : current.variables,
    guidance: patch.guidance
      ? normalizeGuidance({ ...current.guidance, ...patch.guidance })
      : current.guidance,
    summary: patch.summary
      ? normalizeSummary({ ...current.summary, ...patch.summary })
      : current.summary,
    memoryMode:
      patch.memoryMode === undefined ? current.memoryMode : normalizeMemoryMode(patch.memoryMode),
    nexus: normalizeNexusSettings({ ...current.nexus, ...patch.nexus }),
    coCreator: patch.coCreator
      ? normalizeCoCreator({
          ...current.coCreator,
          ...patch.coCreator,
          sideChat: { ...current.coCreator.sideChat, ...patch.coCreator.sideChat },
          // Nested one level deeper than the rest, so it needs its own spread or toggling
          // one field would reset the other seven.
          exampleFields: {
            ...current.coCreator.exampleFields,
            ...(patch.coCreator.exampleFields ?? {}),
          },
          exampleSets:
            patch.coCreator.exampleSets !== undefined
              ? patch.coCreator.exampleSets
              : current.coCreator.exampleSets,
          quickCommands: Array.isArray(patch.coCreator.quickCommands)
            ? patch.coCreator.quickCommands
            : current.coCreator.quickCommands,
        })
      : current.coCreator,
    // Field-wise like coCreator, and for the same reason — but note the three array
    // sub-fields are guarded on `Array.isArray` rather than merely spread, and the merge map
    // on `isRecord` the way `characterRatings` is: `normalizeArena` turns a non-array into an
    // empty one, so `{"arena": {"contenders": null}}` from a stale tab would otherwise wipe a
    // pool whose ratings history it cannot restore.
    arena: patch.arena
      ? normalizeArena({
          ...current.arena,
          ...patch.arena,
          contenders: Array.isArray(patch.arena.contenders)
            ? patch.arena.contenders
            : current.arena.contenders,
          cardPool: Array.isArray(patch.arena.cardPool)
            ? patch.arena.cardPool
            : current.arena.cardPool,
          probes: Array.isArray(patch.arena.probes) ? patch.arena.probes : current.arena.probes,
          // The client sends the whole map (it holds the loaded settings), so a real object
          // replaces wholesale — the `backgroundEffects` semantics — while a `null` keeps it.
          mergedContenders:
            isRecord(patch.arena.mergedContenders) || patch.arena.mergedContenders === undefined
              ? (patch.arena.mergedContenders ?? current.arena.mergedContenders)
              : current.arena.mergedContenders,
        })
      : current.arena,
    dialogueColors: patch.dialogueColors
      ? normalizeDialogueColors({
          ...current.dialogueColors,
          ...patch.dialogueColors,
          characters:
            patch.dialogueColors.characters === undefined
              ? current.dialogueColors.characters
              : patch.dialogueColors.characters,
          personas:
            patch.dialogueColors.personas === undefined
              ? current.dialogueColors.personas
              : patch.dialogueColors.personas,
        })
      : current.dialogueColors,
    // A wholesale array like `collapsedCharacterFolders`, but normalised: a stale tab or a
    // malformed body like `{"quickCommands": null}` must not wipe the user's commands.
    quickCommands,
    composerLayouts: isRecord(patch.composerLayouts)
      ? normalizeComposerLayouts(
          {
            single: patch.composerLayouts.single ?? current.composerLayouts.single,
          },
          current.composerLayouts,
          quickCommands,
        )
      : normalizeComposerLayouts(current.composerLayouts, current.composerLayouts, quickCommands),
    // Normalised on the way in as well as on read, so the cap is enforced where the client
    // cannot skip it — this list is appended to on every persona switch.
    recentPersonaIds: Array.isArray(patch.recentPersonaIds)
      ? normalizeRecentPersonaIds(patch.recentPersonaIds)
      : current.recentPersonaIds,
    // Same treatment, same reason: `{"regexScripts": null}` from a stale tab must not
    // wipe scripts the user wrote by hand.
    regexScripts: Array.isArray(patch.regexScripts)
      ? normalizeRegexScripts(patch.regexScripts)
      : current.regexScripts,
    // A record keyed by avatar filenames, so a stale tab or `{"characterRatings": null}`
    // must not wipe the ratings — the quick-commands guard, applied to a map.
    characterRatings:
      isRecord(patch.characterRatings) || patch.characterRatings === undefined
        ? normalizeCharacterRatings(
            patch.characterRatings === undefined
              ? current.characterRatings
              : patch.characterRatings,
          )
        : current.characterRatings,
    // The ratings' guard, for the crops beside them.
    characterCrops:
      isRecord(patch.characterCrops) || patch.characterCrops === undefined
        ? normalizeCharacterCrops(
            patch.characterCrops === undefined ? current.characterCrops : patch.characterCrops,
          )
        : current.characterCrops,
    // Same guard for the background→effect pairings. The client always sends the whole
    // map (it holds the loaded settings), so a real object replaces wholesale — the
    // `dialogueColors` semantics — while `{"backgroundEffects": null}` keeps the map.
    backgroundEffects:
      isRecord(patch.backgroundEffects) || patch.backgroundEffects === undefined
        ? normalizeBackgroundEffects(
            patch.backgroundEffects === undefined
              ? current.backgroundEffects
              : patch.backgroundEffects,
          )
        : current.backgroundEffects,
    backgroundEffectLayer:
      patch.backgroundEffectLayer === 'behind' || patch.backgroundEffectLayer === 'front'
        ? patch.backgroundEffectLayer
        : current.backgroundEffectLayer,
    characterListSort:
      patch.characterListSort === 'name' || patch.characterListSort === 'rating'
        ? patch.characterListSort
        : current.characterListSort,
    hiddenTags: Array.isArray(patch.hiddenTags)
      ? normalizeHiddenTags(patch.hiddenTags)
      : current.hiddenTags,
    // PINNED, like `connections`: only `recordBackupMade` writes it, so a stale tab sending
    // the settings it loaded can never wind the last backup back.
    lastBackupAt: current.lastBackupAt,
  };
}

/** An ISO time that parses, or null. */
function normalizeTimestamp(value: unknown): string | null {
  return typeof value === 'string' && Number.isFinite(Date.parse(value)) ? value : null;
}

/** Merge a partial update and persist. */
export function saveSettings(patch: SettingsPatch): AppSettings {
  const current = getSettings();
  const next = nextRevision(mergeSettings(current, patch));

  atomicWriteSync(PATHS.settings, `${JSON.stringify(next, null, 2)}\n`);
  cache = next;
  return next;
}

/** Note that a library backup was just built. Called by the export route alone. */
export function recordBackupMade(at = new Date()): AppSettings {
  const next = nextRevision({ ...getSettings(), lastBackupAt: at.toISOString() });
  atomicWriteSync(PATHS.settings, `${JSON.stringify(next, null, 2)}\n`);
  cache = next;
  return next;
}

/**
 * Drop the memoized copy, so the next read comes from whatever settings.json is current.
 *
 * Used by tests, and by the data-directory move — the cached settings belong to the old
 * root and would otherwise be written back over the new one.
 */
export function resetSettingsCache(): void {
  cache = null;
}

/**
 * Whether two connections name the same endpoint. The API key belongs to the endpoint
 * — provider plus base URL — not to the connection's identity, so this is the test for
 * "does the stored key still apply?" after an edit or in a client-submitted probe.
 * Compared after `normalizeBase`, because `http://x/v1` and `http://x/v1/` are one
 * endpoint and a trailing-slash edit must not look like a move.
 */
export function sameEndpoint(
  a: Pick<Connection, 'provider' | 'baseUrl'>,
  b: Pick<Connection, 'provider' | 'baseUrl'>,
): boolean {
  return a.provider === b.provider && normalizeBase(a.baseUrl) === normalizeBase(b.baseUrl);
}

/** The lowest free `<provider label> N`; the first connection takes the bare label. */
export function nextConnectionName(connections: Connection[], provider: ProviderId): string {
  const base = PROVIDERS[provider].label;
  const taken = new Set(connections.map((connection) => connection.name));

  let n = 1;
  let candidate = base;
  while (taken.has(candidate)) {
    n += 1;
    candidate = `${base} ${n}`;
  }
  return candidate;
}

/**
 * Merge a patch into one entry, normalising the result. Pure, so the merge rules are
 * testable without a filesystem. Returns null when the id names no entry. The id is
 * forced back: it keys the secret store and the selection, so a patch cannot move an
 * entry to a new identity (which would read another connection's key).
 */
export function applyConnectionPatch(
  connections: Connection[],
  id: string,
  patch: Record<string, unknown>,
): Connection[] | null {
  const index = connections.findIndex((connection) => connection.id === id);
  if (index === -1) return null;

  const merged = normalizeConnectionEntry({ ...connections[index], ...patch, id });
  if (!merged) return null;

  const next = [...connections];
  next[index] = merged;
  return next;
}

/**
 * Remove one entry, its reasoning preferences, and every app-wide model pick that ran on it.
 * Pure. Returns null when the id names no entry. A slot left empty follows chat or reports
 * itself unconfigured;
 * per-session picks and Arena contenders keep their refs and report the missing connection
 * when resolved, so nothing changes model behind anyone's back.
 */
export function dropConnection(
  settings: Pick<
    AppSettings,
    | 'connections'
    | 'models'
    | 'recentModels'
    | 'favoriteModels'
    | 'chatReasoningEfforts'
    | 'coCreatorReasoningEfforts'
  >,
  id: string,
): Pick<
  AppSettings,
  | 'connections'
  | 'models'
  | 'recentModels'
  | 'favoriteModels'
  | 'chatReasoningEfforts'
  | 'coCreatorReasoningEfforts'
> | null {
  if (!settings.connections.some((connection) => connection.id === id)) return null;

  const connections = settings.connections.filter((connection) => connection.id !== id);
  const models: ModelSlots = normalizeModelSlots(settings.models, connections);
  return {
    connections,
    models,
    recentModels: normalizeRecentModels(settings.recentModels, connections),
    favoriteModels: normalizeFavoriteModels(settings.favoriteModels, connections),
    chatReasoningEfforts: normalizeChatReasoningEfforts(settings.chatReasoningEfforts, connections),
    coCreatorReasoningEfforts: normalizeCoCreatorReasoningEfforts(
      settings.coCreatorReasoningEfforts,
      connections,
    ),
  };
}

/** Persist settings built by the connection mutators below. */
function writeSettings(next: AppSettings): AppSettings {
  const bumped = nextRevision(next);
  atomicWriteSync(PATHS.settings, `${JSON.stringify(bumped, null, 2)}\n`);
  cache = bumped;
  return bumped;
}

/** Every persisted change takes the next number, so a response can never outrank its present. */
function nextRevision(next: AppSettings): AppSettings {
  return { ...next, settingsRevision: (next.settingsRevision ?? 0) + 1 };
}

/**
 * Create a connection server-side.
 *
 * The id and the name are minted here, not by the client: two fast "New connection"
 * clicks — or two tabs — then serialize through this process and each gets its own
 * entry and a collision-free name, instead of one overwriting the other's captured
 * array.
 */
export function addConnection(provider: ProviderId): AppSettings {
  const current = getSettings();
  const connection: Connection = {
    id: crypto.randomUUID(),
    name: nextConnectionName(current.connections, provider),
    provider,
    baseUrl: PROVIDERS[provider].defaultBaseUrl,
    showReasoning: true,
  };

  return writeSettings({ ...current, connections: [...current.connections, connection] });
}

/** Edit one entry. Returns null when the id names no entry. */
export function patchConnectionEntry(
  id: string,
  patch: Record<string, unknown>,
): AppSettings | null {
  const current = getSettings();
  const connections = applyConnectionPatch(current.connections, id, patch);
  if (!connections) return null;

  return writeSettings({ ...current, connections });
}

/** Remove one entry, its model picks and preferences. Null when the id names no entry. */
export function deleteConnectionEntry(id: string): AppSettings | null {
  const current = getSettings();
  const dropped = dropConnection(current, id);
  if (!dropped) return null;

  return writeSettings({ ...current, ...dropped });
}

/** Re-key or remove the local dialogue colour attached to a character filename. */
export function reassignCharacterDialogueColor(
  current: AppSettings,
  oldAvatar: string,
  newAvatar: string | null,
): AppSettings | null {
  if (!Object.hasOwn(current.dialogueColors.characters, oldAvatar)) return null;

  const characters = { ...current.dialogueColors.characters };
  const value = characters[oldAvatar]!;
  delete characters[oldAvatar];
  if (newAvatar !== null) characters[newAvatar] = value;
  return { ...current, dialogueColors: { ...current.dialogueColors, characters } };
}

/** Remove local appearance state when a stable persona id is deleted. */
export function removePersonaDialogueColor(
  current: AppSettings,
  personaId: string,
): AppSettings | null {
  if (!Object.hasOwn(current.dialogueColors.personas, personaId)) return null;

  const personas = { ...current.dialogueColors.personas };
  delete personas[personaId];
  return { ...current, dialogueColors: { ...current.dialogueColors, personas } };
}

/**
 * Re-key or remove the rating attached to a character filename. The avatar filename is the
 * identity everything else keys on, so a rename moves the rating with it and a delete takes
 * it out. Returns null when there was nothing to move — no save needed.
 */
export function reassignCharacterRating(
  current: AppSettings,
  oldAvatar: string,
  newAvatar: string | null,
): AppSettings | null {
  const ratings = rekeyAvatar(current.characterRatings, oldAvatar, newAvatar);
  return ratings ? { ...current, characterRatings: ratings } : null;
}

/** The rating's rule for a character's face-strip crop: it follows the file, or goes with it. */
export function reassignCharacterCrop(
  current: AppSettings,
  oldAvatar: string,
  newAvatar: string | null,
): AppSettings | null {
  const crops = rekeyAvatar(current.characterCrops, oldAvatar, newAvatar);
  return crops ? { ...current, characterCrops: crops } : null;
}

/** Move one avatar-keyed entry to a new key, or drop it; null when there was no entry. */
function rekeyAvatar(
  map: Record<string, number>,
  oldAvatar: string,
  newAvatar: string | null,
): Record<string, number> | null {
  if (!Object.hasOwn(map, oldAvatar)) return null;
  const next = { ...map };
  const value = next[oldAvatar]!;
  delete next[oldAvatar];
  if (newAvatar !== null) next[newAvatar] = value;
  return next;
}

/**
 * Repoint the global-lorebook selection when a standalone book is renamed or removed.
 *
 * `globalLorebooks` rides the settings index signature rather than a declared field, so it
 * is read defensively: anything that is not an array of strings is left alone. Pure, so the
 * rewrite rule is testable without a filesystem. Returns the updated settings, or null when
 * nothing referenced the old id and there is nothing to persist.
 */
export function reassignGlobalLorebooks(
  current: AppSettings,
  oldId: string,
  newId: string | null,
): AppSettings | null {
  const stored = current.globalLorebooks;
  if (!Array.isArray(stored) || !stored.includes(oldId)) return null;

  const next =
    newId === null
      ? stored.filter((id) => id !== oldId)
      : stored.map((id) => (id === oldId ? newId : id));

  return { ...current, globalLorebooks: next };
}

/**
 * Re-key or remove avatar filenames referenced in saved example sets.
 * When oldAvatar is renamed to newAvatar, occurrences of oldAvatar become newAvatar.
 * When oldAvatar is deleted (newAvatar is null), oldAvatar is removed from any set.
 * Returns updated AppSettings, or null if no sets referenced oldAvatar.
 */
export function reassignCharacterExampleSets(
  current: AppSettings,
  oldAvatar: string,
  newAvatar: string | null,
): AppSettings | null {
  const sets = current.coCreator.exampleSets;
  if (!sets || sets.length === 0) return null;

  let changed = false;
  const updatedSets: ExampleSet[] = sets.map((set) => {
    if (!set.cards.includes(oldAvatar)) return set;
    changed = true;
    const cards =
      newAvatar === null
        ? set.cards.filter((card) => card !== oldAvatar)
        : set.cards.map((card) => (card === oldAvatar ? newAvatar : card));
    return { ...set, cards };
  });

  if (!changed) return null;

  return {
    ...current,
    coCreator: {
      ...current.coCreator,
      exampleSets: updatedSets,
    },
  };
}

/**
 * Re-key or remove the card's slot in the Arena blind-draw pool. The pool stores the same
 * PNG filenames everything else keys on, so a rename carries the slot to the new identity —
 * the draw filters the pool against the library, and a stale entry would silently drop the
 * renamed card from every future round — and a delete takes it out rather than leaving a
 * dead id squatting in the list. Returns null when the pool never named the card — no save
 * needed.
 */
export function reassignArenaCardPool(
  current: AppSettings,
  oldAvatar: string,
  newAvatar: string | null,
): AppSettings | null {
  if (!current.arena.cardPool.includes(oldAvatar)) return null;

  const cardPool =
    newAvatar === null
      ? current.arena.cardPool.filter((id) => id !== oldAvatar)
      : current.arena.cardPool.map((id) => (id === oldAvatar ? newAvatar : id));
  return { ...current, arena: { ...current.arena, cardPool } };
}

/**
 * Repoint or clear preset references when a preset is renamed or deleted.
 * Updates `AppSettings.presetId`, `AppSettings.coCreator.presetId` and `AppSettings.arena.presetId` — on delete the
 * arena's null means "follow the active preset", which is exactly the degradation wanted.
 */
export function reassignPreset(
  current: AppSettings,
  oldId: string,
  newId: string | null,
): AppSettings | null {
  let changed = false;
  let presetId = current.presetId;
  if (presetId === oldId) {
    presetId = newId;
    changed = true;
  }
  let coCreatorPresetId = current.coCreator.presetId;
  if (coCreatorPresetId === oldId) {
    coCreatorPresetId = newId;
    changed = true;
  }
  let arenaPresetId = current.arena.presetId;
  if (arenaPresetId === oldId) {
    arenaPresetId = newId;
    changed = true;
  }
  if (!changed) return null;
  return {
    ...current,
    presetId,
    coCreator: { ...current.coCreator, presetId: coCreatorPresetId },
    arena: { ...current.arena, presetId: arenaPresetId },
  };
}
