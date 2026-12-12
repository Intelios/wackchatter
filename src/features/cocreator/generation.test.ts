import { describe, expect, test } from 'bun:test';
import { blankCardData } from '@shared/card/blank.ts';
import { assistantPlaceholder, setText, userMessage } from '@shared/chat/message.ts';
import { CONTINUE_DESIGN_REPLY, cocreatorContextLimit } from '@shared/cocreator/generation.ts';
import { captureSideSnapshot } from '@shared/cocreator/sideChat.ts';
import { createDefaultPreset } from '@shared/prompt/defaults.ts';
import type { TokenCounter } from '@shared/prompt/token-cache.ts';
import { DEFAULT_EXAMPLE_FIELDS } from '@shared/types/cocreator.ts';
import { measureCharacterContext } from './characterContext.ts';
import { renderExamples } from './examples.ts';
import { buildDesignGeneration } from './generation.ts';
import { DRAFT_REFERENCE_LEAD } from './prompt.ts';
import { renderDraftBlock, seedStash } from './seed.ts';
import { SIDE_CHAT_BOUNDARY, SIDE_CHAT_INSTRUCTION } from './sidePrompt.ts';

const counter: TokenCounter = {
  countText: (text) => text.length,
  countChat: (messages) => messages.reduce((sum, message) => sum + message.content.length + 4, 3),
};
const request = {
  preset: createDefaultPreset(),
  connection: {
    id: 'test',
    name: 'Test',
    provider: 'custom' as const,
    model: 'model',
    baseUrl: 'http://localhost',
  },
  settings: {},
  systemPrompt: 'Design partner.',
  exampleBlock: '',
  countTokens: counter,
  streaming: true,
};
const user = userMessage('u', 'You', 'Write the character.', null);
/** A sent message's text, whether or not it carries a cache mark. */
const text = (message: { content: string | Array<{ text: string }> } | undefined) =>
  typeof message?.content === 'string'
    ? message.content
    : (message?.content.map((part) => part.text).join('') ?? '');
const cutoff = setText(
  assistantPlaceholder('a', 'Assistant'),
  '````card:description\nA keeper who',
  { extra: { truncated: true } },
);

describe('design generation requests and recovery', () => {
  const exampleNames = ['Seori', 'Mika', 'Niamh', 'Giselle', 'Sunhi', 'Rosie'];
  const exampleBlock = renderExamples(
    exampleNames.map((name) => ({
      avatar: `${name}.png`,
      card: {
        ...blankCardData(name),
        description: `${name} description {{char}}.`,
        first_mes: `${name} first message {{user}}.`,
        scenario: 'Unselected scenario.',
      },
    })),
    {
      ...DEFAULT_EXAMPLE_FIELDS,
      personality: false,
      scenario: false,
      tags: false,
    },
    counter,
  ).text;
  const existing = {
    avatar: 'Kohana.png',
    folder: '',
    name: 'Kohana',
    description: 'The existing character.',
    creator: '',
    tags: [],
    character_version: '',
    hasLorebook: false,
    modified: 0,
    card: {
      data: {
        ...blankCardData('Kohana'),
        description: 'Kohana accepted description.',
        first_mes: 'Kohana accepted first message.',
        alternate_greetings: ['Kohana alternate greeting.'],
      },
    },
  };
  const draftBlock = renderDraftBlock(seedStash(existing, ''), existing.card);

  test.each(['send', 'swipe', 'continue'] as const)(
    '%s keeps every example in the one system message and pins the card after the conversation',
    (mode) => {
      const result = buildDesignGeneration({
        ...request,
        mode,
        exampleBlock,
        draftBlock,
        messages: [user, mode === 'continue' ? cutoff : assistantPlaceholder('a', 'Assistant')],
      });
      const systems = result.body.messages.filter((m) => m.role === 'system');
      expect(systems).toHaveLength(1);
      expect(result.body.messages[0]).toBe(systems[0]!);
      expect(systems[0]!.content).toBe([request.systemPrompt, exampleBlock].join('\n\n'));
      for (const name of exampleNames) {
        expect(systems[0]!.content).toContain(`${name} description {{char}}.`);
        expect(systems[0]!.content).toContain(`${name} first message {{user}}.`);
      }
      expect(systems[0]!.content).not.toContain('Unselected scenario.');
      // The card is the last thing the model reads, labelled as data rather than a request,
      // at the end of the user turn it follows rather than a second user turn of its own.
      const card = result.body.messages.at(-1)!;
      expect(card.role).toBe('user');
      expect(text(card).endsWith(`\n\n${DRAFT_REFERENCE_LEAD}\n\n${draftBlock}`)).toBe(true);
      expect(text(card)).toContain('Kohana accepted description.');
      expect(text(card)).toContain('Kohana alternate greeting.');
      expect(
        text(card).startsWith(mode === 'continue' ? CONTINUE_DESIGN_REPLY : 'Write the character.'),
      ).toBe(true);
      // Strict chat templates refuse two turns of one role in a row.
      const roles = result.body.messages.map((m) => m.role);
      expect(roles.some((role, i) => i > 0 && role === roles[i - 1])).toBe(false);
    },
  );

  test('filing into the card changes only the last message; everything before it is reusable', () => {
    const messages = [user, setText(assistantPlaceholder('a', 'Assistant'), 'A first take.'), user];
    const before = buildDesignGeneration({
      ...request,
      mode: 'send',
      exampleBlock,
      draftBlock,
      messages,
    });
    const after = buildDesignGeneration({
      ...request,
      mode: 'send',
      exampleBlock,
      draftBlock: `${draftBlock}\n\nDescription:\nNewly filed text.`,
      messages,
    });
    expect(after.body.messages.slice(0, -1)).toEqual(before.body.messages.slice(0, -1));
    expect(text(after.body.messages.at(-1))).toContain('Newly filed text.');
  });

  test('Claude marks the instructions and the latest message for an hour, never the card', () => {
    const claude = {
      ...request.connection,
      provider: 'openrouter' as const,
      model: 'anthropic/claude-sonnet-5.5',
    };
    const messages = [user, setText(assistantPlaceholder('a', 'Assistant'), 'A first take.'), user];
    for (const sideSnapshot of [
      undefined,
      captureSideSnapshot({
        systemPrompt: 'Frozen.',
        exampleBlock: '',
        draftBlock,
        messages: [user],
      }),
    ]) {
      const result = buildDesignGeneration({
        ...request,
        connection: claude,
        mode: 'send',
        exampleBlock,
        draftBlock,
        messages,
        ...(sideSnapshot ? { sideSnapshot } : {}),
      });
      const sent = result.body.messages;
      const marked = sent.flatMap((m, i) => (Array.isArray(m.content) ? [i] : []));
      const last = sideSnapshot ? sent.length - 1 : sent.length - 2;
      expect(marked).toEqual([0, last]);
      for (const index of marked) {
        expect(
          (sent[index]!.content as Array<{ cache_control: unknown }>)[0]!.cache_control,
        ).toEqual({ type: 'ephemeral', ttl: '1h' });
      }
      if (!sideSnapshot) expect(text(sent.at(-1))).toContain(DRAFT_REFERENCE_LEAD);
    }
    const plain = buildDesignGeneration({
      ...request,
      mode: 'send',
      exampleBlock,
      draftBlock,
      messages,
    });
    expect(JSON.stringify(plain.body)).not.toContain('cache_control');
  });

  test.each(['send', 'swipe', 'continue'] as const)(
    'side %s keeps frozen examples and the card in the only system message',
    (mode) => {
      const sideSnapshot = captureSideSnapshot({
        systemPrompt: request.systemPrompt,
        exampleBlock,
        draftBlock,
        messages: [user],
      });
      const result = buildDesignGeneration({
        ...request,
        mode,
        sideSnapshot,
        messages: [user, mode === 'continue' ? cutoff : assistantPlaceholder('a', 'Assistant')],
      });
      const systems = result.body.messages.filter((m) => m.role === 'system');
      expect(systems).toHaveLength(1);
      expect(result.body.messages[0]).toBe(systems[0]!);
      expect(systems[0]!.content).toContain(request.systemPrompt);
      expect(systems[0]!.content).toContain(SIDE_CHAT_INSTRUCTION);
      expect(systems[0]!.content).toContain(exampleBlock);
      expect(systems[0]!.content).toContain(draftBlock);
      expect(result.body.messages.find((m) => m.content === SIDE_CHAT_BOUNDARY)?.role).toBe('user');
    },
  );
  test('side generation includes frozen background while an ordinary main request never includes side history', () => {
    const sideSnapshot = {
      capturedAt: 1,
      systemPrompt: 'Frozen instructions.',
      exampleBlock: '',
      messages: [{ role: 'user' as const, content: 'Her favourite bird is a puffin.' }],
    };
    const messages = [
      userMessage('side-user', 'You', 'Side-only question.', null),
      assistantPlaceholder('side-reply', 'Assistant'),
    ];
    const side = buildDesignGeneration({ ...request, mode: 'send', messages, sideSnapshot });
    expect(side.body.messages.some((m) => text(m).includes('puffin'))).toBe(true);
    expect(side.body.messages.at(-1)?.content).toBe('Side-only question.');
    const main = buildDesignGeneration({ ...request, mode: 'send', messages: [user] });
    expect(JSON.stringify(main.body.messages)).not.toContain('Side-only');
    expect(JSON.stringify(main.body.messages)).not.toContain('Frozen instructions');
  });

  test('side overflow rejects both an oversized latest question and a continuation that drops its source', () => {
    const sideSnapshot = { capturedAt: 1, systemPrompt: 'Frozen.', exampleBlock: '', messages: [] };
    const huge = userMessage('huge-side', 'You', 'x'.repeat(20000), null);
    expect(() =>
      buildDesignGeneration({
        ...request,
        mode: 'send',
        messages: [huge],
        sideSnapshot,
        settings: { outputTokens: 1, contextTokens: 16384 },
      }),
    ).toThrow('latest side message');
    expect(() =>
      buildDesignGeneration({
        ...request,
        mode: 'continue',
        messages: [user, setText(cutoff, 'x'.repeat(20000))],
        sideSnapshot,
        settings: { outputTokens: 1, contextTokens: 16384 },
      }),
    ).toThrow('latest side message');
  });
  test('a send carries no reply cap, whatever the chat preset says', () => {
    const result = buildDesignGeneration({
      ...request,
      mode: 'send',
      messages: [user, assistantPlaceholder('a', 'Assistant')],
    });
    expect(Object.hasOwn(result.body, 'max_tokens')).toBe(false);
    expect(result.body.messages.at(-1)).toEqual({ role: 'user', content: 'Write the character.' });
    expect(result.prefix).toBe('');
  });

  test('continuation sends the exact partial card block and requests its remainder', () => {
    const result = buildDesignGeneration({
      ...request,
      mode: 'continue',
      messages: [user, cutoff],
    });
    expect(result.prefix).toBe('````card:description\nA keeper who');
    expect(result.body.messages.at(-2)).toEqual({ role: 'assistant', content: result.prefix });
    expect(result.body.messages.at(-1)?.role).toBe('user');
    expect(result.body.messages.at(-1)?.content).toContain('closing fence');
    // The input objects are the durable original take, and must remain untouched.
    expect(cutoff.swipes).toEqual([result.prefix]);
  });

  test('an oversized latest instruction is rejected, never sent with its content missing', () => {
    const huge = userMessage('big', 'You', 'x'.repeat(9000), null);
    expect(() =>
      buildDesignGeneration({
        ...request,
        mode: 'send',
        messages: [huge],
        settings: { outputTokens: 1, contextTokens: 16384 },
      }),
    ).toThrow('latest message');
  });

  test.each(['main', 'side'] as const)(
    'a %s request whose window the catalogue does not state is never blocked by the fallback size',
    (target) => {
      const heavy = { ...request, systemPrompt: 'x'.repeat(200_000) };
      const messages = [user, assistantPlaceholder('a', 'Assistant')];
      const sideSnapshot =
        target === 'side'
          ? captureSideSnapshot({
              systemPrompt: heavy.systemPrompt,
              exampleBlock: '',
              messages: [user],
            })
          : undefined;
      const blocked = () =>
        buildDesignGeneration({
          ...heavy,
          mode: 'send',
          messages,
          ...(sideSnapshot ? { sideSnapshot } : {}),
          settings: { outputTokens: 1, contextTokens: 128_000 },
        });
      expect(blocked).toThrow(target === 'side' ? "side chat's model" : 'do not fit this model');
      // Assumed window: no limit of ours, the provider's own limit is the only check left.
      const sent = buildDesignGeneration({
        ...heavy,
        mode: 'send',
        messages,
        ...(sideSnapshot ? { sideSnapshot } : {}),
        settings: {
          outputTokens: 1,
          contextTokens: cocreatorContextLimit({ tokens: 128_000, assumed: true }),
        },
      });
      expect(sent.body.messages[0]?.content).toContain('x'.repeat(200_000));
      expect(sent.body.messages.at(-1)).toEqual({ role: 'user', content: 'Write the character.' });
    },
  );

  test('continuation refuses a budget that drops the text being continued', () => {
    const huge = setText(cutoff, 'x'.repeat(9000));
    expect(() =>
      buildDesignGeneration({
        ...request,
        mode: 'continue',
        messages: [user, huge],
        settings: { outputTokens: 1, contextTokens: 16384 },
      }),
    ).toThrow('latest message');
  });
});

describe('Co-Creator reasoning effort overrides', () => {
  const claude = {
    id: 'or',
    name: 'OpenRouter',
    provider: 'openrouter' as const,
    model: 'anthropic/claude-sonnet-4.5',
    baseUrl: 'https://openrouter.ai/api/v1',
  };
  const google = {
    id: 'google',
    name: 'Google',
    provider: 'custom' as const,
    model: 'gemini-3.8-flash',
    baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai',
  };

  test('absent effort follows the sampler preset; explicit Auto overrides a high preset without mutating it', () => {
    const preset = {
      ...createDefaultPreset(),
      temperature: 0.7,
      reasoning_effort: 'high' as const,
    };
    const snapshot = structuredClone(preset);
    Object.freeze(preset);

    const inherited = buildDesignGeneration({
      ...request,
      connection: { ...request.connection, provider: 'openrouter' },
      preset,
      mode: 'send',
      messages: [user, assistantPlaceholder('a', 'Assistant')],
    });
    expect(inherited.body.reasoning).toEqual({ exclude: false, effort: 'high' });

    const overriddenAuto = buildDesignGeneration({
      ...request,
      connection: { ...request.connection, provider: 'openrouter' },
      preset,
      reasoningEffort: 'auto',
      mode: 'send',
      messages: [user, assistantPlaceholder('a', 'Assistant')],
    });
    expect(overriddenAuto.body.reasoning).toEqual({ exclude: false });
    expect(Object.hasOwn(overriddenAuto.body, 'reasoning_effort')).toBe(false);
    expect(preset).toEqual(snapshot);
  });

  test('Claude and Gemini honor Co-Creator effort overrides in both main and side requests', () => {
    const preset = {
      ...createDefaultPreset(),
      temperature: 0.6,
      reasoning_effort: 'auto' as const,
    };
    const main = buildDesignGeneration({
      ...request,
      connection: claude,
      preset,
      reasoningEffort: 'high',
      mode: 'send',
      messages: [user, assistantPlaceholder('a', 'Assistant')],
    });
    expect(main.body.reasoning).toEqual({ exclude: false, max_tokens: 16000 });
    expect(main.body.max_tokens).toBe(48000);
    expect(Object.hasOwn(main.body, 'temperature')).toBe(false);

    const sideSnapshot = captureSideSnapshot({
      systemPrompt: request.systemPrompt,
      exampleBlock: '',
      messages: [user],
    });
    const side = buildDesignGeneration({
      ...request,
      connection: google,
      preset,
      reasoningEffort: 'medium',
      sideSnapshot,
      mode: 'send',
      messages: [userMessage('su', 'You', 'Side?', null), assistantPlaceholder('sa', 'Assistant')],
    });
    expect(side.body.extra_body).toEqual({
      google: { thinking_config: { include_thoughts: true, thinking_level: 'medium' } },
    });
  });

  test('context measurement reserves thinking headroom matching the overridden effort', () => {
    const preset = { ...createDefaultPreset(), reasoning_effort: 'auto' as const };
    const withoutThinking = measureCharacterContext({
      messages: [user],
      preset,
      model: claude,
      contextTokens: 131072,
      settings: {},
      systemPrompt: 'Design.',
      exampleBlock: '',
      draftBlock: '',
      countTokens: counter,
    });
    const withHighThinking = measureCharacterContext({
      messages: [user],
      preset,
      reasoningEffort: 'high',
      model: claude,
      contextTokens: 131072,
      settings: {},
      systemPrompt: 'Design.',
      exampleBlock: '',
      draftBlock: '',
      countTokens: counter,
    });
    expect(withHighThinking.budget.reservedTokens).toBeGreaterThan(
      withoutThinking.budget.reservedTokens,
    );
    expect(withHighThinking.budget.promptTokens).toBeLessThan(withoutThinking.budget.promptTokens);
  });
});
