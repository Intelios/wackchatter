import { describe, expect, test } from 'bun:test';
import { assemblePrompt } from '@shared/prompt/assemble.ts';
import { createDefaultPreset } from '@shared/prompt/defaults.ts';
import type { TokenCounter } from '@shared/prompt/token-cache.ts';
import type { ResolvedModel } from '@shared/providers/types.ts';
import type { CardDataV2 } from '@shared/types/card.ts';
import type { ChatMessage, Persona } from '@shared/types/chat.ts';
import type { Preset } from '@shared/types/preset.ts';
import type { PresetTestEvidence } from '@shared/types/preset-cocreator.ts';
import type { RegexScript } from '@shared/types/regex.ts';
import { REGEX_PLACEMENT, REGEX_SUBSTITUTE } from '@shared/types/regex.ts';
import type { WorldInfoEntry, WorldInfoSettings } from '@shared/types/worldinfo.ts';
import { createWorldInfoEntry, DEFAULT_WI_SETTINGS, WI_POSITION } from '@shared/types/worldinfo.ts';
import type { WorldInfoSource } from '@shared/worldinfo/activate.ts';
import { worldInfoForChat } from '../lore/worldInfoForChat.ts';
import {
  appendPresetTestUserMessage,
  batchConversationMessage,
  buildPresetTestBatch,
  buildPresetTestReport,
  createPresetTest,
  dismissPendingProposals,
  editPresetTestMessage,
  enqueuePresetTestReport,
  evidenceForSelectedResponse,
  NO_CARD_DEFAULT_NAME,
  noCardCharacter,
  type PreparedPresetTestRequest,
  preparePresetTestRequest,
  REPORT_DEFAULT_REQUEST,
  reportConversationMessage,
  restartPresetTest,
  selectPresetTestSwipe,
  settlePresetTestGeneration,
  updateProposedTest,
} from './testing.ts';

/** One token per word, so the parity assertions read as word counts. */
const countTokens: TokenCounter = {
  countText: (text) => (text.trim() ? text.trim().split(/\s+/).length : 0),
  countChat: (messages) =>
    messages.reduce((total, message) => total + countText0(message.content), 0),
};
const countText0 = (text: string) => (text.trim() ? text.trim().split(/\s+/).length : 0);

function makeCharacter(overrides: Partial<CardDataV2> = {}): CardDataV2 {
  return {
    name: 'Seraphina',
    description: 'A forest guardian.',
    personality: 'Kind and watchful.',
    scenario: 'A glade in Eldoria.',
    first_mes: 'Welcome, {{user}}. The trees missed you.',
    mes_example: '',
    creator_notes: '',
    system_prompt: '',
    post_history_instructions: '',
    alternate_greetings: ['*She waves from the canopy.*', 'You again, {{user}}?'],
    tags: [],
    creator: '',
    character_version: '',
    extensions: {},
    ...overrides,
  };
}

const persona: Persona = {
  id: 'p1',
  name: 'Ari',
  description: 'A scholar with ink-stained fingers.',
  avatar: null,
};

const connection: ResolvedModel = {
  id: 'conn-1',
  name: 'Test connection',
  provider: 'custom',
  baseUrl: 'https://api.example.com/v1',
  model: 'test-model',
};

let nextLoreUid = 0;
function loreEntry(partial: Partial<WorldInfoEntry> = {}): WorldInfoEntry {
  return { ...createWorldInfoEntry(nextLoreUid++), content: 'glade lore', ...partial };
}

function loreSource(entries: WorldInfoEntry[]): WorldInfoSource {
  const record: Record<string, WorldInfoEntry> = {};
  for (const entry of entries) record[String(entry.uid)] = entry;
  return { kind: 'global', name: 'Test book', book: { name: 'Test book', entries: record } };
}

function regexScript(overrides: Partial<RegexScript> = {}): RegexScript {
  return {
    id: 'rx-1',
    scriptName: 'test script',
    findRegex: '',
    replaceString: '',
    trimStrings: [],
    placement: [REGEX_PLACEMENT.USER_INPUT, REGEX_PLACEMENT.AI_OUTPUT],
    disabled: false,
    markdownOnly: false,
    promptOnly: true,
    runOnEdit: true,
    substituteRegex: REGEX_SUBSTITUTE.NONE,
    minDepth: null,
    maxDepth: null,
    ...overrides,
  };
}

function scenario(overrides: Partial<Parameters<typeof createPresetTest>[0]> = {}) {
  return {
    characterId: 'Seraphina.png',
    character: makeCharacter(),
    greetingIndex: 0,
    persona: null,
    worldInfoSources: [] as WorldInfoSource[],
    worldInfoSettings: { ...DEFAULT_WI_SETTINGS } as WorldInfoSettings,
    regexScripts: [] as RegexScript[],
    variables: { local: {}, global: { sharedTheme: 'dawn' } },
    ...overrides,
  };
}

/** Prepare a send the way usePresetTesting does, with the dispatch-time preset captured. */
function prepareSend(
  test: ReturnType<typeof createPresetTest>,
  preset: Preset,
  overrides: Partial<Parameters<typeof preparePresetTestRequest>[0]> = {},
): PreparedPresetTestRequest | null {
  return preparePresetTestRequest({
    test,
    kind: 'send',
    preset,
    connection,
    countTokens,
    ...overrides,
  });
}

describe('scenario snapshots', () => {
  test('a new chat remembers its preset, testing model and draft; restart copies the setup only', () => {
    const testChat = createPresetTest(scenario(), 'Compare', {
      presetSource: { kind: 'library', id: 'Other' },
      testingSettings: {
        model: { connectionId: 'conn-1', modelId: 'test-model' },
        maxTokens: 1024,
        temperature: 0.2,
        reasoningEffort: 'auto',
      },
    });
    testChat.composerDraft = 'unfinished question';
    const restarted = restartPresetTest(testChat);

    expect(restarted.presetSource).toEqual({ kind: 'library', id: 'Other' });
    expect(restarted.testingSettings).toEqual(testChat.testingSettings);
    expect(restarted.composerDraft).toBe('');
    expect(restarted.messages).toHaveLength(1);
  });

  test('a test freezes the scenario: later changes to the inputs do not leak in', () => {
    const input = scenario();
    const test = createPresetTest(input);

    input.character.name = 'Someone Else';
    input.variables.global.sharedTheme = 'dusk';
    input.worldInfoSources.push(loreSource([loreEntry({ constant: true })]));

    expect(test.scenario.character.name).toBe('Seraphina');
    expect(test.scenario.variables.global).toEqual({ sharedTheme: 'dawn' });
    expect(test.scenario.worldInfoSources).toHaveLength(0);
  });

  test('the chosen greeting opens the transcript, resolved only at assembly time', () => {
    const test = createPresetTest(scenario({ greetingIndex: 1 }));

    expect(test.messages).toHaveLength(1);
    expect(test.messages[0]!.mes).toBe('*She waves from the canopy.*');
    // The alternate stays the only swipe: choosing it is not swiping within all greetings.
    expect(test.messages[0]!.swipes).toEqual(['*She waves from the canopy.*']);

    const macroTest = createPresetTest(scenario({ greetingIndex: 2 }));
    // Macros survive in storage and resolve during packing, like a normal chat's greeting.
    expect(macroTest.messages[0]!.mes).toContain('{{user}}');
    const prepared = prepareSend(macroTest, createDefaultPreset());
    expect(
      prepared?.assembled.messages.some((message) => message.content.includes('{{user}}')),
    ).toBe(false);
  });

  test('restart keeps the same scenario snapshot and starts a fresh transcript', () => {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(test, 'hello', createDefaultPreset())!;
    const restarted = restartPresetTest(withUser);

    expect(restarted.scenario).toEqual(test.scenario);
    expect(restarted.id).not.toBe(test.id);
    expect(restarted.messages).toHaveLength(1);
    expect(restarted.evidence).toHaveLength(0);
  });
});

describe('send-time macro resolution and variable isolation', () => {
  test('outgoing text resolves once at send; setvar writes stay inside the test', () => {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(
      test,
      '{{setvar::mood::playful}}{{char}}, {{getglobalvar::sharedTheme}} mood?',
      createDefaultPreset(),
    )!;

    const sent = withUser.messages.at(-1)!;
    expect(sent.is_user).toBe(true);
    expect(sent.mes).toBe('Seraphina, dawn mood?');
    expect(withUser.localVariables).toEqual({ mood: 'playful' });
    // The scenario's frozen copy is the write target for locals, never the app's globals.
    expect(withUser.scenario.variables.global).toEqual({ sharedTheme: 'dawn' });
  });

  test('a global write lands in the test private copy, not the original map', () => {
    const frozen = { sharedTheme: 'dawn' };
    const test = createPresetTest(scenario({ variables: { local: {}, global: frozen } }));
    const withUser = appendPresetTestUserMessage(
      test,
      '{{setglobalvar::sharedTheme::storm}} noted',
      createDefaultPreset(),
    )!;

    expect(withUser.globalVariables.sharedTheme).toBe('storm');
    expect(frozen.sharedTheme).toBe('dawn');
  });

  test('a persona is recorded on the user message it was sent as', () => {
    const bare = createPresetTest(scenario());
    const anonymous = appendPresetTestUserMessage(bare, 'hi', createDefaultPreset())!;
    expect(anonymous.messages.at(-1)!.name).toBe('User');
    expect(anonymous.messages.at(-1)!.persona_id).toBeNull();

    const withPersona = createPresetTest(scenario({ persona }));
    const named = appendPresetTestUserMessage(withPersona, 'hi', createDefaultPreset())!;
    expect(named.messages.at(-1)!.name).toBe('Ari');
    expect(named.messages.at(-1)!.persona_id).toBe('p1');
  });

  test('editing a message never resolves macros again', () => {
    const test = createPresetTest(scenario());
    const edited = editPresetTestMessage(test, test.messages[0]!.id, 'Hello {{char}}!');

    expect(edited.messages[0]!.mes).toBe('Hello {{char}}!');
  });
});

describe('assembly parity', () => {
  test('the test request is the request normal chat generation would build', () => {
    const source = loreSource([
      loreEntry({ constant: true, content: 'ALWAYS ON', position: WI_POSITION.before }),
      loreEntry({ key: ['canopy'], content: 'CANOPY LORE' }),
    ]);
    const scripts = [
      regexScript({
        findRegex: '/whispers/g',
        replaceString: 'SHOUTS',
        placement: [REGEX_PLACEMENT.USER_INPUT],
      }),
    ];
    const test = createPresetTest(scenario({ worldInfoSources: [source], regexScripts: scripts }));
    const withUser = appendPresetTestUserMessage(
      test,
      'the canopy whispers',
      createDefaultPreset(),
    )!;
    const preset = createDefaultPreset();

    const prepared = prepareSend(withUser, preset);
    expect(prepared?.assembled.ok).toBe(true);
    if (!prepared?.assembled.ok) return;

    // The same two calls useChat makes, with the same inputs: worldInfoForChat then
    // assemblePrompt. Anything the test path does differently shows up here as a diff.
    const lore = worldInfoForChat({
      sources: withUser.scenario.worldInfoSources,
      messages: prepared.messages,
      settings: withUser.scenario.worldInfoSettings,
      preset,
      chatId: withUser.id,
      countTokens,
    });
    const direct = assemblePrompt({
      preset,
      character: withUser.scenario.character,
      persona: null,
      messages: prepared.messages,
      worldInfoBefore: lore?.before,
      worldInfoAfter: lore?.after,
      worldInfoDepth: lore?.depth,
      memoryMode: 'off',
      localVariables: withUser.localVariables,
      globalVariables: withUser.globalVariables,
      countTokens,
      seed: withUser.id,
      regexScripts: withUser.scenario.regexScripts,
    });
    expect(prepared.assembled.messages).toEqual(direct.messages);

    const prompt = JSON.stringify(prepared.assembled.messages);
    expect(prompt).toContain('ALWAYS ON');
    expect(prompt).toContain('CANOPY LORE');
    expect(prompt).toContain('the canopy');
    // Prompt-only regex ran during packing: the model sees the rewritten word.
    expect(prompt).toContain('SHOUTS');
    expect(prompt).not.toContain('whispers');
  });

  test('documentation never reaches a Co-Creator test provider request', () => {
    const test = createPresetTest(scenario());
    const base = createDefaultPreset();
    const preset: Preset = {
      ...base,
      prompts: [
        ...base.prompts!,
        {
          identifier: 'docs',
          name: 'Author notes',
          role: 'documentation',
          content: 'PRIVATE PRESET RATIONALE',
        },
      ],
      prompt_order: base.prompt_order!.map((list) =>
        Number(list.character_id) === 100001
          ? { ...list, order: [...list.order, { identifier: 'docs', enabled: true }] }
          : list,
      ),
    };
    const withUser = appendPresetTestUserMessage(test, 'hello', preset)!;
    const prepared = prepareSend(withUser, preset)!;
    const body = JSON.stringify(prepared.body);

    expect(body).not.toContain('PRIVATE PRESET RATIONALE');
    expect(body).not.toContain('documentation');
    expect(prepared.assembled.tokenCounts.docs).toBe(0);
  });

  test('the placeholder excludes itself from its own prompt', () => {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(test, 'hello', createDefaultPreset())!;
    const prepared = prepareSend(withUser, createDefaultPreset());

    expect(prepared?.target.mes).toBe('');
    expect(prepared?.assembled.messages.every((message) => message.content.trim() !== '')).toBe(
      true,
    );
  });

  test('generation captures the preset at dispatch; later edits cannot reach it', () => {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(test, 'hello', createDefaultPreset())!;
    const preset = createDefaultPreset();
    const revision = { revision: 7, preset } as const;
    const prepared = prepareSend(withUser, revision.preset)!;

    // The caller keeps editing after dispatch — the prepared snapshot must not move.
    preset.temperature = 0.01;
    preset.prompts = [];

    expect(prepared.body).not.toBeNull();
    expect((prepared.body as Record<string, unknown>).temperature).not.toBe(0.01);
  });
});

describe('swipes, regenerate and failure recovery', () => {
  function settledTest() {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(test, 'hello', createDefaultPreset())!;
    const prepared = prepareSend(withUser, createDefaultPreset())!;
    return { withUser, prepared };
  }

  test('regenerate replaces the response and drops its alternates, keeping evidence', () => {
    const { withUser, prepared } = settledTest();
    const settled = settlePresetTestGeneration({
      test: withUser,
      prepared,
      evidence: [],
      text: 'first reply',
      reasoning: '',
    });

    const regenerate = preparePresetTestRequest({
      test: settled,
      kind: 'regenerate',
      preset: createDefaultPreset(),
      connection,
      countTokens,
    })!;
    const reply = regenerate.messages.at(-1)!;
    expect(regenerate.replacedResponse).toBe('first reply');
    // resetSwipes: the old reply is gone as an alternate, exactly like the chat reducer.
    expect(reply.swipes).toEqual(['']);
    expect(reply.swipe_id).toBe(0);
  });

  test('an overswipe appends and keeps every alternate cached', () => {
    const { withUser, prepared } = settledTest();
    const alternateEvidence: PresetTestEvidence = {
      id: 'ev-alt',
      created: 1,
      messageId: prepared.target.id,
      swipeIndex: 1,
      draftRevision: 0,
      presetUsed: {
        source: { kind: 'library', id: 'Other' },
        label: 'Other',
        version: 'alternate-version',
      },
      connectionId: 'conn-1',
      model: 'test-model',
      generationId: 'gen-1',
      kind: 'send',
      status: 'complete',
      responseText: 'alternate one',
      messages: [],
      body: null,
      tokenCounts: {},
      totalTokens: 0,
      droppedMessages: 0,
      macroWarnings: [],
    };
    const settled = settlePresetTestGeneration({
      test: withUser,
      prepared,
      evidence: [
        {
          ...alternateEvidence,
          id: 'ev-main',
          swipeIndex: 0,
          presetUsed: { source: { kind: 'draft' }, label: 'Working draft', revision: 0 },
          responseText: 'main reply',
        },
        alternateEvidence,
      ],
      text: 'main reply',
      reasoning: '',
      alternates: [
        {
          text: 'alternate one',
          info: { send_date: 't' },
          evidence: alternateEvidence,
        },
      ],
    });

    const reply = settled.messages.at(-1)!;
    expect(reply.swipes).toEqual(['main reply', 'alternate one']);
    expect(reply.swipe_id).toBe(0);
    // Each swipe carries its own evidence identity, so the inspector can open either.
    expect(reply.swipe_info?.[1]?.extra?.preset_test_evidence_id).toBe('ev-alt');
    expect(reply.swipe_info?.[1]?.extra?.preset_test_used).toEqual({
      source: { kind: 'library', id: 'Other' },
      label: 'Other',
      version: 'alternate-version',
    });

    const swiping = preparePresetTestRequest({
      test: settled,
      kind: 'swipe',
      preset: createDefaultPreset(),
      connection,
      countTokens,
    })!;
    expect(swiping.messages.at(-1)!.swipes).toEqual(['main reply', 'alternate one', '']);
    expect(swiping.messages.at(-1)!.swipe_id).toBe(2);

    // Swiping within the cached array moves the selection without generating.
    const selected = selectPresetTestSwipe(settled, reply.id, 1);
    expect(selected.messages.at(-1)!.swipe_id).toBe(1);
    expect(selected.messages.at(-1)!.mes).toBe('alternate one');
    expect(
      evidenceForSelectedResponse(selected, selected.messages.at(-1)!)?.presetUsed?.version,
    ).toBe('alternate-version');
  });

  test('a failed generation undoes exactly what starting it did', () => {
    const { withUser, prepared } = settledTest();
    const before = withUser.messages.length;
    const settled = settlePresetTestGeneration({
      test: withUser,
      prepared,
      evidence: [],
      text: '',
      reasoning: '',
    });

    expect(settled.messages).toHaveLength(before);
    expect(settled.messages.at(-1)!.is_user).toBe(true);
  });

  test('a partial reply survives an aborted generation, labeled with its evidence', () => {
    const { withUser, prepared } = settledTest();
    const settled = settlePresetTestGeneration({
      test: withUser,
      prepared,
      evidence: [
        {
          id: 'ev-1',
          created: 1,
          messageId: prepared.target.id,
          swipeIndex: 0,
          draftRevision: 4,
          connectionId: 'conn-1',
          model: 'test-model',
          generationId: 'gen-1',
          kind: 'send',
          status: 'aborted',
          responseText: 'partial',
          messages: [],
          body: null,
          tokenCounts: {},
          totalTokens: 0,
          droppedMessages: 0,
          macroWarnings: [],
        },
      ],
      text: 'partial',
      reasoning: 'half a thought',
    });

    const reply = settled.messages.at(-1)!;
    expect(reply.mes).toBe('partial');
    expect(reply.extra?.preset_test_evidence_id).toBe('ev-1');
    expect(reply.extra?.preset_revision).toBe(4);
    expect(reply.extra?.model).toBe('test-model');
    expect(settled.evidence[0]!.responseText).toBe('partial');
  });
});

describe('shared reports', () => {
  function sharedTest() {
    const test = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(test, 'hello', createDefaultPreset())!;
    const prepared = prepareSend(withUser, createDefaultPreset())!;
    const evidence = {
      id: 'ev-1',
      created: 1,
      messageId: prepared.target.id,
      swipeIndex: 0,
      draftRevision: 4,
      presetUsed: { source: { kind: 'draft' as const }, label: 'Working draft', revision: 4 },
      connectionId: 'conn-1',
      model: 'test-model',
      generationId: 'gen-1',
      kind: 'send' as const,
      status: 'complete' as const,
      responseText: 'the reply under review',
      messages: [{ role: 'system' as const, content: 'SECRET ASSEMBLED PROMPT' }],
      body: { model: 'test-model', temperature: 1 },
      tokenCounts: { main: 10 },
      totalTokens: 12,
      droppedMessages: 0,
      macroWarnings: [],
      promptTokens: 12,
      completionTokens: 4,
      cacheReadTokens: 6,
      cacheWriteTokens: 2,
    };
    const settled = settlePresetTestGeneration({
      test: withUser,
      prepared,
      evidence: [evidence],
      text: 'the reply under review',
      reasoning: '',
    });
    return { settled, prepared };
  }

  test('a batch freezes chosen replies, preserves notes, and sends one turn', () => {
    const { settled } = sharedTest();
    const report = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: 'Compare how this preset handles the greeting.',
      includeTranscript: true,
      includePrompt: true,
      includeDiagnostics: true,
    });
    const queue = enqueuePresetTestReport(
      {
        items: [],
        note: 'Which preset gives the stronger reply?',
        includeTranscript: true,
        includePrompt: false,
        includeDiagnostics: true,
      },
      report,
    );
    const batch = buildPresetTestBatch(queue);
    const message = batchConversationMessage(batch);
    const edited = editPresetTestMessage(settled, settled.messages.at(-1)!.id, 'edited later');

    expect(enqueuePresetTestReport(queue, report).items).toHaveLength(1);
    expect(batch.reports).toHaveLength(1);
    expect(batch.reports[0]?.note).toBe('Compare how this preset handles the greeting.');
    expect(batch.reports[0]?.testTitle).toBe(settled.title);
    expect(batch.reports[0]?.replyText).toBe('the reply under review');
    expect(batch.reports[0]?.presetUsed?.revision).toBe(4);
    expect(batch.reports[0]?.evidence?.messages).toEqual([]);
    expect(batch.reports[0]?.transcript?.at(-1)?.mes).toBe('the reply under review');
    expect(edited.messages.at(-1)?.mes).toBe('edited later');
    expect(message.role).toBe('report');
    expect(message.batch?.reports).toHaveLength(1);
    expect(message.content).toContain('Which preset gives the stronger reply?');
    expect(message.content).toContain('Compare how this preset handles the greeting.');

    const withoutDiagnostics = buildPresetTestBatch({
      ...queue,
      includePrompt: true,
      includeDiagnostics: false,
    });
    expect(withoutDiagnostics.reports[0]!.evidence).toBeDefined();
    expect(withoutDiagnostics.reports[0]!.evidence).not.toHaveProperty('cacheReadTokens');
    expect(withoutDiagnostics.reports[0]!.evidence).not.toHaveProperty('cacheWriteTokens');
  });

  test('one chat can queue replies made with different presets', () => {
    const { settled: first } = sharedTest();
    const next = appendPresetTestUserMessage(first, 'And now?', createDefaultPreset())!;
    const prepared = prepareSend(next, createDefaultPreset())!;
    const second = settlePresetTestGeneration({
      test: next,
      prepared,
      evidence: [
        {
          ...first.evidence[0]!,
          id: 'ev-2',
          messageId: prepared.target.id,
          presetUsed: {
            source: { kind: 'library', id: 'Other' },
            label: 'Other',
            version: 'version-two',
          },
          responseText: 'second reply',
        },
      ],
      text: 'second reply',
      reasoning: '',
    });
    const report = (messageId: string) =>
      buildPresetTestReport({
        test: second,
        throughMessageId: messageId,
        note: '',
        includeTranscript: true,
        includePrompt: true,
        includeDiagnostics: true,
      });
    const firstReport = report(first.messages.at(-1)!.id);
    const secondReport = report(second.messages.at(-1)!.id);
    const batch = buildPresetTestBatch({
      items: [firstReport, secondReport],
      note: '',
      includeTranscript: true,
      includePrompt: true,
      includeDiagnostics: true,
    });

    expect(batch.reports).toHaveLength(2);
    expect(batch.reports[0]!.transcript?.at(-1)?.mes).toBe('the reply under review');
    expect(batch.reports[1]!.transcript?.at(-1)?.mes).toBe('second reply');
    expect(batch.reports[0]!.presetUsed?.revision).toBe(4);
    expect(batch.reports[1]!.presetUsed?.version).toBe('version-two');
  });

  test('a report is an immutable attachment: later edits do not rewrite it', () => {
    const { settled } = sharedTest();
    const report = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: 'feels flat',
      includeTranscript: true,
      includePrompt: true,
      includeDiagnostics: true,
    })!;
    const snapshot = structuredClone(report);

    // Swipes, edits, later turns — none of it reaches what was already shared.
    const edited = editPresetTestMessage(
      settled,
      settled.messages.at(-1)!.id,
      'completely rewritten later',
    );
    const next = appendPresetTestUserMessage(edited, 'another turn', createDefaultPreset())!;

    expect(report).toEqual(snapshot);
    expect(report.transcript?.at(-1)?.mes).toBe('the reply under review');
    expect(next.messages.at(-1)!.mes).toBe('another turn');
  });

  test('omitted sections leave the report without them', () => {
    const { settled } = sharedTest();
    const report = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: '',
      includeTranscript: false,
      includePrompt: false,
      includeDiagnostics: false,
    })!;

    expect(report.transcript).toBeUndefined();
    expect(report.replyText).toBe('the reply under review');
    // With neither prompt nor diagnostics wanted, no evidence rides along at all.
    expect(report.evidence).toBeUndefined();

    // Keep diagnostics, drop the prompt: the evidence travels, stripped of the request.
    const withoutPrompt = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: '',
      includeTranscript: false,
      includePrompt: false,
      includeDiagnostics: true,
    })!;
    expect(withoutPrompt.evidence?.messages).toEqual([]);
    expect(withoutPrompt.evidence?.body).toBeNull();
    expect(withoutPrompt.evidence?.tokenCounts).toEqual({ main: 10 });
    expect(withoutPrompt.evidence?.droppedMessages).toBe(0);

    const withoutDiagnostics = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: '',
      includeTranscript: false,
      includePrompt: true,
      includeDiagnostics: false,
    });
    expect(withoutDiagnostics.evidence).toBeDefined();
    expect(withoutDiagnostics.evidence).not.toHaveProperty('promptTokens');
    expect(withoutDiagnostics.evidence).not.toHaveProperty('completionTokens');
    expect(withoutDiagnostics.evidence).not.toHaveProperty('cacheReadTokens');
    expect(withoutDiagnostics.evidence).not.toHaveProperty('cacheWriteTokens');

    const minimal = reportConversationMessage(report);
    expect(minimal.role).toBe('report');
    expect(minimal.report?.id).toBe(report.id);
  });

  test('the transcript is cut at the chosen response, not the whole test', () => {
    const { settled } = sharedTest();
    const withNext = appendPresetTestUserMessage(settled, 'later turn', createDefaultPreset())!;
    const replyId = settled.messages.at(-1)!.id;

    const report = buildPresetTestReport({
      test: withNext,
      throughMessageId: replyId,
      note: '',
      includeTranscript: true,
      includePrompt: false,
      includeDiagnostics: false,
    })!;

    expect(report.transcript!.at(-1)!.id).toBe(replyId);
    expect(report.transcript!.some((message) => message.mes === 'later turn')).toBe(false);
  });

  test('the report is the user turn: the note leads, the data follows', () => {
    const { settled } = sharedTest();
    const report = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: '  She still knows my name too early  ',
      includeTranscript: true,
      includePrompt: false,
      includeDiagnostics: false,
    });

    const message = reportConversationMessage(report);
    expect(message.content.startsWith('She still knows my name too early\n\n')).toBe(true);
    const data = message.content.slice(message.content.indexOf('{'));
    expect(JSON.parse(data)).toEqual(JSON.parse(JSON.stringify(report)));
  });

  test('a report sent without a note still asks for a review', () => {
    const { settled } = sharedTest();
    const report = buildPresetTestReport({
      test: settled,
      throughMessageId: settled.messages.at(-1)!.id,
      note: '   ',
      includeTranscript: false,
      includePrompt: false,
      includeDiagnostics: false,
    });

    expect(reportConversationMessage(report).content.startsWith(REPORT_DEFAULT_REQUEST)).toBe(true);
  });

  test('a message that is not in the test cannot anchor a report', () => {
    const { settled } = sharedTest();
    expect(() =>
      buildPresetTestReport({
        test: settled,
        throughMessageId: 'missing',
        note: '',
        includeTranscript: true,
        includePrompt: false,
        includeDiagnostics: false,
      }),
    ).toThrow();
  });
});

describe('proposed tests', () => {
  test('status changes touch only the matching proposal', () => {
    const proposals = [
      {
        id: 'a',
        message: 'one',
        restart: false,
        rationale: '',
        created: 1,
        status: 'pending' as const,
      },
      {
        id: 'b',
        message: 'two',
        restart: true,
        rationale: '',
        created: 2,
        status: 'pending' as const,
      },
    ];

    const updated = updateProposedTest(proposals, 'a', 'run');
    expect(updated[0]!.status).toBe('run');
    expect(updated[1]!.status).toBe('pending');
  });

  test('dismissing the tray settles only what was still waiting', () => {
    const base = { message: 'm', restart: false, rationale: '', created: 1 };
    const cleared = dismissPendingProposals([
      { ...base, id: 'a', status: 'pending' },
      { ...base, id: 'b', status: 'run' },
      { ...base, id: 'c', status: 'pending' },
    ]);
    expect(cleared.map((proposal) => proposal.status)).toEqual(['dismissed', 'run', 'dismissed']);
  });
});

describe('a test with no character card', () => {
  const noCard = (name = 'Narrator') =>
    createPresetTest(scenario({ characterId: null, character: noCardCharacter(name) }));

  test('starts empty — there is no greeting to open with', () => {
    expect(noCard().messages).toEqual([]);
  });

  test('a blank name falls back to the default rather than an empty {{char}}', () => {
    expect(noCardCharacter('   ').name).toBe(NO_CARD_DEFAULT_NAME);
    expect(noCardCharacter(' Narrator ').name).toBe('Narrator');
  });

  test('{{char}} resolves to the typed name', () => {
    const preset = createDefaultPreset();
    const sent = appendPresetTestUserMessage(noCard(), 'Hello {{char}}.', preset);
    expect(sent?.messages.at(-1)?.mes).toBe('Hello Narrator.');
  });

  test('the prompt keeps the preset and carries no card blocks', () => {
    const preset = createDefaultPreset();
    preset.prompts = preset.prompts!.map((prompt) =>
      prompt.identifier === 'main' ? { ...prompt, content: 'House rules for {{char}}.' } : prompt,
    );
    const sent = appendPresetTestUserMessage(noCard(), 'Hello.', preset)!;
    const prepared = prepareSend(sent, preset)!;
    expect(prepared.assembled.ok).toBe(true);

    const contents = prepared.assembled.messages.map((message) => String(message.content));
    // Empty card fields assemble to nothing — no blank system messages stand in for them.
    expect(contents.every((content) => content.trim())).toBe(true);
    expect(contents).toContain('House rules for Narrator.');
    expect(contents.at(-1)).toBe('Hello.');
    // The same preset with a card sends strictly more: the card's own blocks.
    const withCard = prepareSend(
      appendPresetTestUserMessage(createPresetTest(scenario()), 'Hello.', preset)!,
      preset,
    )!;
    expect(withCard.assembled.messages.length).toBeGreaterThan(contents.length);
  });
});

describe('bench prompt caching', () => {
  const claude: ResolvedModel = {
    ...connection,
    provider: 'openrouter',
    model: 'anthropic/claude-haiku-5.5',
  };
  const preset = createDefaultPreset();
  // The card's post-history instructions leave a tail after the transcript.
  const bench = appendPresetTestUserMessage(
    createPresetTest(
      scenario({ character: makeCharacter({ post_history_instructions: 'Stay in the glade.' }) }),
    ),
    'hello',
    preset,
  )!;

  /** Whether the request marked its last message. */
  function endMarked(prepared: PreparedPresetTestRequest | null) {
    const sent = prepared?.body?.messages as Array<{ content: unknown }>;
    expect(JSON.stringify(sent.at(-1))).toContain('Stay in the glade.');
    expect(JSON.stringify(sent)).toContain('cache_control');
    return Array.isArray(sent.at(-1)!.content);
  }

  test('a send leaves the tail unmarked; a Rerun or regenerate marks it for the next one', () => {
    const sent = prepareSend(bench, preset, { connection: claude });
    expect(endMarked(sent)).toBe(false);
    const settled = settlePresetTestGeneration({
      test: bench,
      prepared: sent!,
      evidence: [],
      text: 'first reply',
      reasoning: '',
    });
    for (const kind of ['swipe', 'regenerate'] as const) {
      expect(
        endMarked(
          preparePresetTestRequest({
            test: settled,
            kind,
            preset,
            connection: claude,
            countTokens,
          }),
        ),
      ).toBe(true);
    }
  });

  test('a send marks its end once this test’s replies are usually rerun', () => {
    const [greeting, hello] = bench.messages;
    const rerun: ChatMessage = {
      id: 'r1',
      name: 'Seraphina',
      is_user: false,
      is_system: false,
      mes: 'one',
      send_date: '',
      swipes: ['one', 'two'],
      swipe_id: 0,
      swipe_info: [
        { send_date: '', extra: { generation_id: 'g1' } },
        { send_date: '', extra: { generation_id: 'g2' } },
      ],
    };
    const earlier: ChatMessage = { ...hello!, id: 'u0', mes: 'earlier' };
    const history = { ...bench, messages: [greeting!, earlier, rerun, hello!] };
    expect(endMarked(prepareSend(history, preset, { connection: claude }))).toBe(true);
  });
});

describe('bench reasoning effort overrides', () => {
  test('uses the preset effort when unset, and applies a per-model override without mutating the preset', () => {
    const preset: Preset = { ...createDefaultPreset(), temperature: 0.7, reasoning_effort: 'high' };
    const snapshot = structuredClone(preset);
    Object.freeze(preset);
    const openRouterConnection: ResolvedModel = {
      ...connection,
      provider: 'openrouter',
      model: 'openai/o4-mini',
    };

    const testChat = createPresetTest(scenario());
    const withUser = appendPresetTestUserMessage(testChat, 'Hello.', preset)!;

    const inherited = prepareSend(withUser, preset, { connection: openRouterConnection })!;
    expect(inherited.body?.reasoning).toEqual({ exclude: false, effort: 'high' });

    const overriddenAuto = prepareSend(withUser, preset, {
      connection: openRouterConnection,
      reasoningEffort: 'auto',
    })!;
    expect(overriddenAuto.body?.reasoning).toEqual({ exclude: false });
    expect(overriddenAuto.assembled.messages).toEqual(inherited.assembled.messages);
    expect(preset).toEqual(snapshot);

    const overriddenLow = prepareSend(withUser, preset, {
      connection: openRouterConnection,
      reasoningEffort: 'low',
    })!;
    expect(overriddenLow.body?.reasoning).toEqual({ exclude: false, effort: 'low' });
  });
});
