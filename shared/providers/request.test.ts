import { describe, expect, test } from 'bun:test';
import { createDefaultPreset } from '../prompt/defaults.ts';
import type { ApiMessage } from '../types/chat.ts';
import type { Preset } from '../types/preset.ts';
import {
  buildHeaders,
  buildRequestBody,
  completionsUrl,
  modelsUrl,
  parseModelList,
  reportsUsage,
} from './request.ts';
import { CLAUDE_UNCAPPED_REPLY } from './responseLength.ts';
import type { ConnectionSettings } from './types.ts';

const messages: ApiMessage[] = [
  { role: 'system', content: 'You are Seraphina.' },
  { role: 'user', content: 'Hello.' },
];

type Target = ConnectionSettings & { model: string };

function connection(overrides: Partial<Target> = {}): Target {
  return {
    provider: 'custom',
    baseUrl: 'https://api.example.com/v1',
    model: 'test-model',
    ...overrides,
  };
}

/** A capped preset, the SillyTavern shape: most tests here are about the number sent. */
function build(preset: Partial<Preset> = {}, conn = connection(), extra = {}) {
  return buildRequestBody({
    messages,
    preset: { ...createDefaultPreset(), openai_max_tokens_unlimited: false, ...preset },
    connection: conn,
    stream: true,
    ...extra,
  });
}

describe('the base body', () => {
  test('carries the model, messages and stream flag', () => {
    const body = build();
    expect(body.model).toBe('test-model');
    expect(body.messages).toBe(messages);
    expect(body.stream).toBe(true);
  });

  test('samplers come from the preset', () => {
    const body = build({
      temperature: 0.7,
      top_p: 0.9,
      frequency_penalty: 0.5,
      presence_penalty: -0.25,
    });
    expect(body.temperature).toBe(0.7);
    expect(body.top_p).toBe(0.9);
    expect(body.frequency_penalty).toBe(0.5);
    expect(body.presence_penalty).toBe(-0.25);
  });

  test('a penalty at its neutral value is left off the wire entirely', () => {
    // Strict OpenAI-compatible endpoints 400 on any key they do not implement, and 0 is
    // the provider-side default — sending it can only lose. hasOwn, not toEqual.
    const body = build();
    expect(Object.hasOwn(body, 'frequency_penalty')).toBe(false);
    expect(Object.hasOwn(body, 'presence_penalty')).toBe(false);
  });

  test('max_tokens comes from the preset, and the request overrides it', () => {
    expect(build({ openai_max_tokens: 512 }).max_tokens).toBe(512);
    expect(build({ openai_max_tokens: 512 }, connection(), { maxTokens: 32 }).max_tokens).toBe(32);
  });

  test('an unlimited preset or a null override sends no max_tokens at all', () => {
    const unlimited = build({ openai_max_tokens: 512, openai_max_tokens_unlimited: true });
    expect(Object.hasOwn(unlimited, 'max_tokens')).toBe(false);
    const overridden = build({ openai_max_tokens: 512 }, connection(), { maxTokens: null });
    expect(Object.hasOwn(overridden, 'max_tokens')).toBe(false);
    // A number in the request still caps an unlimited preset.
    expect(
      build({ openai_max_tokens_unlimited: true }, connection(), { maxTokens: 64 }).max_tokens,
    ).toBe(64);
  });

  test('a preset made here starts unlimited', () => {
    const body = buildRequestBody({
      messages,
      preset: createDefaultPreset(),
      connection: connection(),
      stream: true,
    });
    expect(Object.hasOwn(body, 'max_tokens')).toBe(false);
  });
});

describe('stop sequences', () => {
  test('an absent stop list leaves the key off entirely', () => {
    // hasOwn, not toEqual: `stop: undefined` would satisfy toEqual and still be
    // serialised as `"stop": null` by some JSON paths, which several backends 400 on.
    const body = build();
    expect(Object.hasOwn(body, 'stop')).toBe(false);
  });

  test('an empty stop list leaves the key off entirely', () => {
    const body = build({}, connection(), { stop: [] });
    expect(Object.hasOwn(body, 'stop')).toBe(false);
  });

  test('a populated stop list is sent', () => {
    const body = build({}, connection(), { stop: ['\nUser:'] });
    expect(body.stop).toEqual(['\nUser:']);
  });
});

describe('seed', () => {
  test('-1 means unset and is omitted', () => {
    expect(Object.hasOwn(build({ seed: -1 }), 'seed')).toBe(false);
  });

  test('zero is a real seed and is sent', () => {
    // The case a truthiness guard silently breaks.
    const body = build({ seed: 0 });
    expect(Object.hasOwn(body, 'seed')).toBe(true);
    expect(body.seed).toBe(0);
  });

  test('a positive seed is sent', () => {
    expect(build({ seed: 12345 }).seed).toBe(12345);
  });
});

describe('n', () => {
  test('several completions are asked for', () => {
    expect(build({}, connection(), { completions: 4 }).n).toBe(4);
  });

  test('one completion sends nothing — `n: 1` is the universal default', () => {
    expect(Object.hasOwn(build({}, connection(), { completions: 1 }), 'n')).toBe(false);
  });

  test('a caller that says nothing gets nothing', () => {
    expect(Object.hasOwn(build({}), 'n')).toBe(false);
  });

  // The safety property behind `completions` being a request field rather than a preset
  // read: a summary runs on the user's preset, and must not quietly pay for alternates
  // it has nowhere to put.
  test('preset.n alone never reaches the wire', () => {
    expect(Object.hasOwn(build({ n: 4 }), 'n')).toBe(false);
  });

  test('a fractional count is floored rather than sent as-is', () => {
    expect(build({}, connection(), { completions: 2.7 }).n).toBe(2);
  });
});

describe('provider-specific samplers', () => {
  const samplers = { top_k: 40, min_p: 0.05, top_a: 0.1, repetition_penalty: 1.1 };

  test('a plain OpenAI-compatible endpoint gets none of them, even when the preset sets them', () => {
    const body = build(samplers, connection({ provider: 'custom' }));
    for (const key of ['top_k', 'min_p', 'top_a', 'repetition_penalty']) {
      expect(Object.hasOwn(body, key)).toBe(false);
    }
  });

  test('OpenRouter gets all four', () => {
    const body = build(samplers, connection({ provider: 'openrouter' }));
    expect(body.top_k).toBe(40);
    expect(body.min_p).toBe(0.05);
    expect(body.top_a).toBe(0.1);
    expect(body.repetition_penalty).toBe(1.1);
  });

  test('an extra sampler at its neutral value is omitted even on OpenRouter', () => {
    // OpenRouter forwards samplers to the upstream provider, and some upstreams reject a
    // field they do not implement even at its default — so 0/0/0/1 means "send nothing".
    const body = build(
      { top_k: 0, min_p: 0, top_a: 0, repetition_penalty: 1 },
      connection({ provider: 'openrouter' }),
    );
    for (const key of ['top_k', 'min_p', 'top_a', 'repetition_penalty']) {
      expect(Object.hasOwn(body, key)).toBe(false);
    }
  });
});

describe('OpenRouter routing', () => {
  test('no routing configured means no provider key at all — not an empty object', () => {
    const body = build({}, connection({ provider: 'openrouter' }));
    expect(Object.hasOwn(body, 'provider')).toBe(false);
    expect(Object.hasOwn(body, 'transforms')).toBe(false);
  });

  test('an order list nests allow_fallbacks inside provider, defaulting to true', () => {
    const body = build(
      {},
      connection({ provider: 'openrouter', routing: { order: ['Anthropic', 'Google'] } }),
    );
    expect(body.provider).toEqual({ order: ['Anthropic', 'Google'], allow_fallbacks: true });
  });

  test('allow_fallbacks false is honoured', () => {
    const body = build(
      {},
      connection({
        provider: 'openrouter',
        routing: { order: ['Anthropic'], allow_fallbacks: false },
      }),
    );
    expect((body.provider as Record<string, unknown>).allow_fallbacks).toBe(false);
  });

  test('quantizations alone still produce a provider object', () => {
    const body = build(
      {},
      connection({ provider: 'openrouter', routing: { quantizations: ['fp8'] } }),
    );
    expect(body.provider).toEqual({ quantizations: ['fp8'] });
  });

  test('middleOut becomes the transforms array', () => {
    const body = build({}, connection({ provider: 'openrouter', routing: { middleOut: true } }));
    expect(body.transforms).toEqual(['middle-out']);
  });

  test('routing is ignored for a plain endpoint', () => {
    const body = build({}, connection({ provider: 'custom', routing: { order: ['Anthropic'] } }));
    expect(Object.hasOwn(body, 'provider')).toBe(false);
  });
});

describe('reasoning and usage', () => {
  test('OpenRouter is asked to include reasoning by default', () => {
    const body = build({}, connection({ provider: 'openrouter' }));
    expect(body.reasoning).toEqual({ exclude: false });
  });

  test('showReasoning false excludes it', () => {
    const body = build({}, connection({ provider: 'openrouter', showReasoning: false }));
    expect(body.reasoning).toEqual({ exclude: true });
  });

  test('OpenRouter uses its own usage flag, not OpenAI stream_options', () => {
    const body = build({}, connection({ provider: 'openrouter', reportUsage: true }));
    expect(body.usage).toEqual({ include: true });
    expect(Object.hasOwn(body, 'stream_options')).toBe(false);
  });

  test('a plain endpoint uses stream_options, and only when asked', () => {
    expect(Object.hasOwn(build({}, connection()), 'stream_options')).toBe(false);
    const body = build({}, connection({ reportUsage: true }));
    expect(body.stream_options).toEqual({ include_usage: true });
  });

  test('first-party APIs report usage unless switched off; unknown hosts wait to be asked', () => {
    const official = (baseUrl: string, reportUsage?: boolean) =>
      connection({ baseUrl, ...(reportUsage === undefined ? {} : { reportUsage }) });
    for (const url of [
      'https://api.openai.com/v1',
      'https://generativelanguage.googleapis.com/v1beta/openai/',
      'https://api.deepseek.com',
      'https://api.x.ai/v1',
    ]) {
      expect(reportsUsage(official(url))).toBe(true);
      expect(reportsUsage(official(url, false))).toBe(false);
    }
    expect(reportsUsage(official('https://api.example.com/v1'))).toBe(false);
    expect(reportsUsage(official('http://localhost:11434/v1'))).toBe(false);
    // A lookalike host is not the API.
    expect(reportsUsage(official('https://api.openai.com.example.net/v1'))).toBe(false);
    expect(reportsUsage(official('not a url'))).toBe(false);
  });
});

describe('Google AI Studio OpenAI compatibility', () => {
  const google = (overrides: Partial<Target> = {}) =>
    connection({
      baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai',
      model: 'gemini-3.8-flash',
      showReasoning: true,
      ...overrides,
    });

  test('uses the existing show-reasoning setting to request thought summaries', () => {
    const body = build({}, google());
    expect(body.extra_body).toEqual({
      google: { thinking_config: { include_thoughts: true } },
    });
  });

  test('hides summaries without turning Gemini thinking off', () => {
    const body = build({ reasoning_effort: 'high' }, google({ showReasoning: false }));
    expect(Object.hasOwn(body, 'reasoning_effort')).toBe(false);
    expect(body.extra_body).toEqual({
      google: { thinking_config: { thinking_level: 'high', include_thoughts: false } },
    });
  });

  test('uses a token budget for Gemini 2.5 instead of a thinking level', () => {
    const body = build({ reasoning_effort: 'medium' }, google({ model: 'gemini-2.5-flash' }));
    expect(Object.hasOwn(body, 'reasoning_effort')).toBe(false);
    expect(body.extra_body).toEqual({
      google: { thinking_config: { thinking_budget: 8192, include_thoughts: true } },
    });
  });

  test('does not send Google-specific fields to another custom endpoint', () => {
    const body = build({}, connection({ showReasoning: true }));
    expect(Object.hasOwn(body, 'extra_body')).toBe(false);
  });
});

describe('reasoning effort', () => {
  test('auto sends nothing, so unsupported models see an unchanged request', () => {
    const custom = build({ reasoning_effort: 'auto' });
    expect(Object.hasOwn(custom, 'reasoning_effort')).toBe(false);

    const openrouter = build({ reasoning_effort: 'auto' }, connection({ provider: 'openrouter' }));
    expect(openrouter.reasoning).toEqual({ exclude: false });
  });

  test('an absent effort sends nothing either', () => {
    const body = build({ reasoning_effort: undefined });
    expect(Object.hasOwn(body, 'reasoning_effort')).toBe(false);
  });

  test('low, medium and high pass through on a plain endpoint', () => {
    expect(build({ reasoning_effort: 'low' }).reasoning_effort).toBe('low');
    expect(build({ reasoning_effort: 'medium' }).reasoning_effort).toBe('medium');
    expect(build({ reasoning_effort: 'high' }).reasoning_effort).toBe('high');
  });

  test('min and max are UI conveniences that resolve to low and high', () => {
    expect(build({ reasoning_effort: 'min' }).reasoning_effort).toBe('low');
    expect(build({ reasoning_effort: 'max' }).reasoning_effort).toBe('high');
  });

  test('OpenRouter nests effort inside its reasoning object', () => {
    const body = build({ reasoning_effort: 'medium' }, connection({ provider: 'openrouter' }));
    expect(body.reasoning).toEqual({ exclude: false, effort: 'medium' });
  });

  test('effort coexists with excluded reasoning on OpenRouter', () => {
    const body = build(
      { reasoning_effort: 'high' },
      connection({ provider: 'openrouter', showReasoning: false }),
    );
    expect(body.reasoning).toEqual({ exclude: true, effort: 'high' });
  });
});

describe('Claude thinking on OpenRouter', () => {
  const claude = (overrides: Partial<Target> = {}) =>
    connection({ provider: 'openrouter', model: 'anthropic/claude-sonnet-4.5', ...overrides });

  test('auto leaves thinking off and the request otherwise untouched', () => {
    const body = build({ reasoning_effort: 'auto', top_k: 40 }, claude());
    expect(body.reasoning).toEqual({ exclude: false });
    expect(body.max_tokens).toBe(300);
    // No budget means no reason to strip the samplers.
    expect(body.temperature).toBe(1);
    expect(body.top_k).toBe(40);
  });

  test('an effort buys a budget and raises max_tokens on top of the reply', () => {
    // 50% of 300 is below Anthropic's 1024 floor, so the floor wins.
    const body = build({ reasoning_effort: 'high', openai_max_tokens: 300 }, claude());
    expect(body.reasoning).toEqual({ exclude: false, max_tokens: 1024 });
    expect(body.max_tokens).toBe(1324);
  });

  test('uncapped, the reply gets CLAUDE_UNCAPPED_REPLY on top of the budget', () => {
    const body = build({ reasoning_effort: 'medium', openai_max_tokens_unlimited: true }, claude());
    // 25% of 32000.
    expect(body.reasoning).toEqual({ exclude: false, max_tokens: 8000 });
    expect(body.max_tokens).toBe(CLAUDE_UNCAPPED_REPLY + 8000);
  });

  test('uncapped without thinking, Claude is sent no max_tokens either', () => {
    const body = build({ reasoning_effort: 'auto', openai_max_tokens_unlimited: true }, claude());
    expect(Object.hasOwn(body, 'max_tokens')).toBe(false);
  });

  test('a budget is sent instead of an effort, never alongside it', () => {
    const body = build({ reasoning_effort: 'medium' }, claude());
    expect(Object.hasOwn(body.reasoning as object, 'effort')).toBe(false);
  });

  test('a generous reply budget clears the floor and scales', () => {
    // 95% of 4096.
    const body = build({ reasoning_effort: 'max', openai_max_tokens: 4096 }, claude());
    expect(body.reasoning).toEqual({ exclude: false, max_tokens: 3891 });
    expect(body.max_tokens).toBe(7987);
  });

  test('min is the floor itself, whatever the reply budget', () => {
    const body = build({ reasoning_effort: 'min', openai_max_tokens: 40000 }, claude());
    expect((body.reasoning as { max_tokens: number }).max_tokens).toBe(1024);
  });

  test('a blocking request caps the budget where Anthropic starts demanding a stream', () => {
    const body = build({ reasoning_effort: 'max', openai_max_tokens: 100000 }, claude(), {
      stream: false,
    });
    expect((body.reasoning as { max_tokens: number }).max_tokens).toBe(21333);
  });

  test('samplers Anthropic rejects under thinking are dropped, not zeroed', () => {
    const body = build(
      { reasoning_effort: 'high', top_k: 40, frequency_penalty: 0.5, presence_penalty: -0.25 },
      claude(),
    );
    for (const key of ['temperature', 'top_p', 'top_k', 'min_p', 'top_a', 'repetition_penalty']) {
      expect(Object.hasOwn(body, key)).toBe(false);
    }
    // Penalties are fine — Anthropic never saw them, and OpenRouter drops what it cannot use.
    expect(body.frequency_penalty).toBe(0.5);
    expect(body.presence_penalty).toBe(-0.25);
  });

  test('excluded reasoning still buys the budget, it just is not returned', () => {
    const body = build({ reasoning_effort: 'high' }, claude({ showReasoning: false }));
    expect(body.reasoning).toEqual({ exclude: true, max_tokens: 1024 });
  });

  test('a maxTokens override sizes the budget, not the preset', () => {
    const body = build({ reasoning_effort: 'high', openai_max_tokens: 300 }, claude(), {
      maxTokens: 4096,
    });
    expect(body.reasoning).toEqual({ exclude: false, max_tokens: 2048 });
    expect(body.max_tokens).toBe(6144);
  });

  test('another vendor on OpenRouter keeps the effort shape and its samplers', () => {
    const body = build(
      { reasoning_effort: 'high' },
      connection({ provider: 'openrouter', model: 'openai/gpt-5' }),
    );
    expect(body.reasoning).toEqual({ exclude: false, effort: 'high' });
    expect(body.max_tokens).toBe(300);
    expect(body.temperature).toBe(1);
  });

  test('a plain endpoint is untouched even when the model looks Anthropic', () => {
    const body = build(
      { reasoning_effort: 'high' },
      connection({ provider: 'custom', model: 'anthropic/claude-sonnet-4.5' }),
    );
    expect(body.reasoning_effort).toBe('high');
    expect(Object.hasOwn(body, 'reasoning')).toBe(false);
    expect(body.max_tokens).toBe(300);
  });
});

describe('headers', () => {
  test('a key becomes a bearer token', () => {
    const headers = buildHeaders(connection(), 'sk-test', 'http://localhost:5173');
    expect(headers.authorization).toBe('Bearer sk-test');
  });

  test('a null key produces no Authorization header at all', () => {
    // `Bearer null` makes llama.cpp and KoboldCpp reject a request they would serve.
    const headers = buildHeaders(connection(), null, 'http://localhost:5173');
    expect(Object.hasOwn(headers, 'authorization')).toBe(false);
  });

  test('OpenRouter gets its attribution headers and a stable sticky-session id', () => {
    const headers = buildHeaders(
      connection({ provider: 'openrouter' }),
      'sk-or-test',
      'http://localhost:5173',
      'preset-session-1',
    );
    expect(headers['HTTP-Referer']).toBe('http://localhost:5173');
    expect(headers['X-Title']).toBe('WackChatter');
    expect(headers['x-session-id']).toBe('preset-session-1');
  });

  test('OpenRouter gets no invented session id, and custom headers can override or remove it', () => {
    const anonymous = buildHeaders(
      connection({ provider: 'openrouter' }),
      'sk-or-test',
      'http://localhost:5173',
    );
    expect(Object.hasOwn(anonymous, 'x-session-id')).toBe(false);

    const overridden = buildHeaders(
      connection({ provider: 'openrouter', headers: { 'X-Session-Id': 'proxy-session' } }),
      'sk-or-test',
      'http://localhost:5173',
      'preset-session-1',
    );
    expect(overridden['X-Session-Id']).toBe('proxy-session');
    expect(Object.hasOwn(overridden, 'x-session-id')).toBe(false);

    const removed = buildHeaders(
      connection({ provider: 'openrouter', headers: { 'X-Session-Id': '' } }),
      'sk-or-test',
      'http://localhost:5173',
      'preset-session-1',
    );
    expect(new Headers(removed).has('x-session-id')).toBe(false);
  });

  test('a plain endpoint gets neither', () => {
    const headers = buildHeaders(connection(), 'sk-test', 'http://localhost:5173');
    expect(Object.hasOwn(headers, 'HTTP-Referer')).toBe(false);
    expect(Object.hasOwn(headers, 'X-Title')).toBe(false);
  });

  test('user headers are merged last so a proxy can override our auth', () => {
    const headers = buildHeaders(
      connection({ headers: { authorization: 'Custom abc', 'x-extra': '1' } }),
      'sk-test',
      'http://localhost:5173',
    );
    expect(headers.authorization).toBe('Custom abc');
    expect(headers['x-extra']).toBe('1');
  });

  test('{{key}} resolves to the stored key, whole value or embedded', () => {
    const headers = buildHeaders(
      connection({ headers: { 'x-goog-api-key': '{{key}}', authorization: 'Token {{key}} ok' } }),
      'sk-test',
      'http://localhost:5173',
    );
    expect(headers['x-goog-api-key']).toBe('sk-test');
    expect(headers.authorization).toBe('Token sk-test ok');
  });

  test('a {{key}} header with no stored key is dropped — the literal token must not travel', () => {
    const headers = buildHeaders(
      connection({ headers: { 'x-goog-api-key': '{{key}}' } }),
      null,
      'http://localhost:5173',
    );
    expect(Object.hasOwn(headers, 'x-goog-api-key')).toBe(false);
  });

  test('an empty value removes the header, even one of ours', () => {
    const headers = buildHeaders(
      connection({ headers: { authorization: '', 'x-drop-me': '' } }),
      'sk-test',
      'http://localhost:5173',
    );
    expect(Object.hasOwn(headers, 'authorization')).toBe(false);
    expect(Object.hasOwn(headers, 'x-drop-me')).toBe(false);
  });

  test('user names match ours case-insensitively, so an override cannot duplicate a header', () => {
    const headers = buildHeaders(
      connection({ headers: { Authorization: 'Custom abc' } }),
      'sk-test',
      'http://localhost:5173',
    );
    expect(headers.Authorization).toBe('Custom abc');
    expect(Object.hasOwn(headers, 'authorization')).toBe(false);
  });
});

describe('OpenCode headers', () => {
  const go = connection({ baseUrl: 'https://opencode.ai/zen/go/v1' });
  const appUrl = 'http://localhost:5173';

  test('Go receives a conversation session id and an honest client identity', () => {
    const headers = buildHeaders(go, 'sk-test', appUrl, 'chat-1');
    expect(headers['x-opencode-session']).toBe('chat-1');
    expect(headers['user-agent']).toBe('WackChatter');
    expect(headers.authorization).toBe('Bearer sk-test');
  });

  test('the session stays stable across requests and changes for another conversation', () => {
    expect(buildHeaders(go, null, appUrl, 'chat-1')['x-opencode-session']).toBe('chat-1');
    expect(buildHeaders(go, null, appUrl, 'chat-1')['x-opencode-session']).toBe('chat-1');
    expect(buildHeaders(go, null, appUrl, 'chat-2')['x-opencode-session']).toBe('chat-2');
  });

  test('normalised OpenCode Zen endpoints receive the same session support', () => {
    const headers = buildHeaders(
      connection({ baseUrl: '  https://OpenCode.ai/zen/v1//  ' }),
      null,
      appUrl,
      'design-session',
    );
    expect(headers['x-opencode-session']).toBe('design-session');
    expect(headers['user-agent']).toBe('WackChatter');
  });

  test('session ids are not sent to unrelated or lookalike endpoints', () => {
    for (const baseUrl of [
      'https://openrouter.ai/api/v1',
      'http://localhost:1234/v1',
      'https://opencode.ai.example.com/zen/go/v1',
      'https://example.com/opencode.ai/zen/go/v1',
      'https://opencode.ai@example.com/zen/go/v1',
      'not a URL',
    ]) {
      const headers = buildHeaders(connection({ baseUrl }), null, appUrl, 'private-chat-id');
      expect(Object.hasOwn(headers, 'x-opencode-session')).toBe(false);
      expect(Object.hasOwn(headers, 'user-agent')).toBe(false);
    }
  });

  test('model-list requests identify the client without inventing a conversation', () => {
    const headers = buildHeaders(go, null, appUrl);
    expect(headers['user-agent']).toBe('WackChatter');
    expect(Object.hasOwn(headers, 'x-opencode-session')).toBe(false);
  });

  test('custom headers override automatic OpenCode headers case-insensitively', () => {
    const headers = buildHeaders(
      { ...go, headers: { 'X-OpenCode-Session': 'proxy-session', 'User-Agent': 'MyClient/1.0' } },
      null,
      appUrl,
      'chat-1',
    );
    expect(headers['X-OpenCode-Session']).toBe('proxy-session');
    expect(headers['User-Agent']).toBe('MyClient/1.0');
    expect(Object.hasOwn(headers, 'x-opencode-session')).toBe(false);
    expect(Object.hasOwn(headers, 'user-agent')).toBe(false);
  });

  test('empty custom values can remove automatic OpenCode headers', () => {
    const headers = buildHeaders(
      { ...go, headers: { 'X-OpenCode-Session': '', 'User-Agent': '' } },
      null,
      appUrl,
      'chat-1',
    );
    expect(new Headers(headers).has('x-opencode-session')).toBe(false);
    expect(new Headers(headers).has('user-agent')).toBe(false);
  });
});

describe('urls', () => {
  test('the completions path is appended to the base', () => {
    expect(completionsUrl(connection())).toBe('https://api.example.com/v1/chat/completions');
  });

  test('trailing slashes and whitespace are tolerated', () => {
    expect(completionsUrl(connection({ baseUrl: '  https://api.example.com/v1//  ' }))).toBe(
      'https://api.example.com/v1/chat/completions',
    );
  });

  test('the models path uses the same base', () => {
    expect(modelsUrl(connection())).toBe('https://api.example.com/v1/models');
  });
});

describe('parsing a model list', () => {
  test('reads ids, names, context length and pricing', () => {
    const models = parseModelList({
      data: [
        {
          id: 'anthropic/claude-opus-4',
          name: 'Claude Opus 4',
          context_length: 200000,
          supported_parameters: ['tools', 'reasoning'],
          pricing: {
            prompt: '0.000015',
            completion: '0.000075',
            input_cache_read: '0.0000015',
            input_cache_write: '0.00001875',
          },
        },
      ],
    });

    expect(models).toEqual([
      {
        id: 'anthropic/claude-opus-4',
        name: 'Claude Opus 4',
        contextLength: 200000,
        promptPrice: 0.000015,
        completionPrice: 0.000075,
        cacheReadPrice: 0.0000015,
        cacheWritePrice: 0.00001875,
        supportedParameters: ['tools', 'reasoning'],
      },
    ]);
  });

  test('zero cache prices survive instead of being treated as absent', () => {
    const models = parseModelList({
      data: [
        {
          id: 'free-cache',
          pricing: {
            prompt: '0.00001',
            completion: '0.00002',
            input_cache_read: '0',
            input_cache_write: '0',
          },
        },
      ],
    });
    expect(models[0]).toMatchObject({ cacheReadPrice: 0, cacheWritePrice: 0 });
  });

  test('a bare OpenAI model list works without pricing', () => {
    const models = parseModelList({ data: [{ id: 'gpt-4o' }] });
    expect(models[0]).toEqual({ id: 'gpt-4o', name: 'gpt-4o' });
  });

  test('junk entries are dropped rather than throwing', () => {
    expect(parseModelList({ data: [null, {}, 'x', { id: 'ok' }] })).toEqual([
      { id: 'ok', name: 'ok' },
    ]);
    expect(parseModelList(null)).toEqual([]);
    expect(parseModelList({ data: 'nope' })).toEqual([]);
  });
});
