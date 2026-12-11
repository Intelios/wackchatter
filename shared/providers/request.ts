/**
 * Building the outgoing chat-completion request.
 *
 * Pure on purpose: the API key arrives as a parameter and is never looked up here, so
 * this whole module is unit-testable and can be imported by the browser to produce the
 * exact object it will POST — which is what makes the prompt inspector show the real
 * payload rather than a reconstruction.
 *
 * Two rules are load-bearing and both came from watching SillyTavern work around real
 * backends:
 *  - An empty `stop` must be ABSENT, not `undefined` or `[]`. Several OpenAI-compatible
 *    servers 400 on an empty array.
 *  - `seed` is only sent when >= 0. Zero is a legitimate seed, so the guard cannot be
 *    a truthiness check.
 *
 * The same logic governs every sampler: it ships only when it is off its neutral value
 * (penalties and top_k/min_p/top_a at 0, repetition_penalty at 1). The neutral value is
 * the provider-side default, so omitting it changes nothing on a tolerant endpoint — and
 * strict endpoints reject the whole request over keys they do not implement.
 */

import type { Preset } from '../types/preset.ts';
import { CLAUDE_UNCAPPED_REPLY, responseCap } from './responseLength.ts';
import type {
  ChatCompletionBody,
  ConnectionSettings,
  GenerationRequest,
  ProviderModel,
} from './types.ts';
import { PROVIDERS } from './types.ts';

/** Strip trailing slashes so a user pasting ".../v1/" still works. */
export function normalizeBase(baseUrl: string): string {
  return baseUrl.trim().replace(/\/+$/, '');
}

/**
 * Google's OpenAI-compatible endpoint keeps Gemini-specific request options under
 * `extra_body.google`. Keep this narrow: arbitrary custom endpoints must not receive an
 * unknown field just because their connection has the shared reasoning toggle.
 */
export function isGoogleAiStudioEndpoint(baseUrl: string): boolean {
  try {
    const url = new URL(normalizeBase(baseUrl));
    return (
      url.hostname.toLowerCase() === 'generativelanguage.googleapis.com' &&
      /(?:^|\/)openai$/.test(url.pathname)
    );
  } catch {
    return false;
  }
}

/**
 * First-party APIs that accept `stream_options: {include_usage: true}` and end a stream with
 * the usage the request was billed for. Anything else could be a strict proxy that rejects
 * the unknown key, so it waits for the user to switch reporting on.
 */
const USAGE_REPORTING_HOSTS = new Set([
  'api.openai.com',
  'generativelanguage.googleapis.com',
  'api.deepseek.com',
  'api.x.ai',
  'ollama.com',
]);

/**
 * Whether to ask this connection for real usage. The user's own choice always wins; left
 * unset, the first-party APIs above report and every other endpoint does not. Without it a
 * streamed reply's tokens are only an estimate, and its cache reads are invisible.
 */
export function reportsUsage(
  connection: Pick<ConnectionSettings, 'baseUrl' | 'reportUsage'>,
): boolean {
  if (typeof connection.reportUsage === 'boolean') return connection.reportUsage;
  try {
    return USAGE_REPORTING_HOSTS.has(new URL(normalizeBase(connection.baseUrl)).hostname);
  } catch {
    return false;
  }
}

/** Only OpenCode's own host receives its routing headers, never a lookalike URL. */
function isOpenCodeEndpoint(baseUrl: string): boolean {
  try {
    return new URL(normalizeBase(baseUrl)).hostname === 'opencode.ai';
  } catch {
    return false;
  }
}

function isGeminiModel(model: string): boolean {
  return /(?:^|\/)gemini(?:[-/]|$)/i.test(model.trim());
}

function isGemini25Model(model: string): boolean {
  return /(?:^|\/)gemini-2\.5(?:[-/]|$)/i.test(model.trim());
}

const GOOGLE_GEMINI_25_BUDGETS: Record<string, number> = {
  low: 1024,
  medium: 8192,
  high: 24576,
};

function googleThinkingConfig(
  model: string,
  reasoningEffort: string | undefined,
  includeThoughts: boolean,
): Record<string, unknown> {
  const config: Record<string, unknown> = { include_thoughts: includeThoughts };
  if (reasoningEffort) {
    if (isGemini25Model(model)) {
      const budget = GOOGLE_GEMINI_25_BUDGETS[reasoningEffort];
      if (budget !== undefined) config.thinking_budget = budget;
    } else {
      config.thinking_level = reasoningEffort;
    }
  }
  return config;
}

export function completionsUrl(connection: ConnectionSettings): string {
  return `${normalizeBase(connection.baseUrl)}/chat/completions`;
}

export function modelsUrl(connection: ConnectionSettings): string {
  return `${normalizeBase(connection.baseUrl)}/models`;
}

/**
 * Headers for the upstream request.
 *
 * A null key produces NO Authorization header at all. Sending `Bearer null` makes
 * llama.cpp and KoboldCpp reject a request they would otherwise have served.
 *
 * User headers are resolved after ours, with two rules:
 *  - `{{key}}` in a value becomes the stored API key (every occurrence). With no key
 *    stored, a referencing header is dropped — the literal token must never reach a
 *    provider. That is what lets a header carry a secret (Google's `X-Goog-Api-Key`)
 *    while settings.json, and therefore the browser, only ever sees `{{key}}`.
 *  - An empty value removes the header, even one we would otherwise send — that is how
 *    a gateway that rejects our Bearer header gets it suppressed.
 */
export function buildHeaders(
  connection: ConnectionSettings,
  apiKey: string | null,
  appUrl: string,
  sessionId?: string,
): Record<string, string> {
  const headers: Record<string, string> = {
    'content-type': 'application/json',
  };

  if (apiKey) headers.authorization = `Bearer ${apiKey}`;

  if (connection.provider === 'openrouter') {
    // OpenRouter attributes traffic with these and shows the title in its dashboard.
    headers['HTTP-Referer'] = appUrl;
    headers['X-Title'] = 'WackChatter';
    // Keep multi-request workflows on the endpoint that owns their prompt cache.
    if (sessionId) headers['x-session-id'] = sessionId;
  }

  if (isOpenCodeEndpoint(connection.baseUrl)) {
    // Go requires a stable conversation id for routing and prompt caching. Identify the
    // real client, not OpenCode or a generic HTTP library. Catalogue requests have no id.
    headers['user-agent'] = 'WackChatter';
    if (sessionId) headers['x-opencode-session'] = sessionId;
  }

  const resolved: Record<string, string> = { ...headers };
  for (const [name, raw] of Object.entries(connection.headers ?? {})) {
    const value = raw.includes('{{key}}')
      ? apiKey
        ? // A function replacement: a key containing `$` must not read as a pattern.
          raw.replace(/\{\{key\}\}/g, () => apiKey)
        : ''
      : raw;
    dropHeader(resolved, name);
    if (value !== '') resolved[name] = value;
  }
  return resolved;
}

/**
 * Header names are case-insensitive on the wire, so a user's `Authorization` must
 * replace our `authorization` rather than sit beside it as a duplicate.
 */
function dropHeader(headers: Record<string, string>, name: string): void {
  const lower = name.toLowerCase();
  for (const existing of Object.keys(headers)) {
    if (existing.toLowerCase() === lower) delete headers[existing];
  }
}

/** `min`/`max` are UI conveniences; the wire only knows low/medium/high. */
const REASONING_EFFORT_MAP: Record<string, string> = { min: 'low', max: 'high' };

/** `auto` (and absent) sends nothing — unsupported models must see an unchanged request. */
function resolveReasoningEffort(preset: Preset): string | undefined {
  const effort = preset.reasoning_effort;
  if (!effort || effort === 'auto') return undefined;
  return REASONING_EFFORT_MAP[effort] ?? effort;
}

/**
 * An Anthropic model on OpenRouter, matched by id prefix.
 *
 * OpenRouter namespaces every Anthropic model as `anthropic/claude-…`. The id is the only
 * signal available: this module is pure so the browser can build the exact payload, and the
 * model catalogue lives in a component's state, not here. SillyTavern matches on the model id
 * for the same reason.
 */
export function isAnthropicModel(model: string): boolean {
  return model.trim().toLowerCase().startsWith('anthropic/');
}

/**
 * Share of the reply budget each effort spends on thinking. SillyTavern's ratios verbatim
 * (`calculateClaudeBudgetTokens`), so a preset means the same thing in both apps. `min` is the
 * floor itself, which is why its ratio is zero rather than a fraction.
 */
const CLAUDE_BUDGET_RATIO: Record<string, number> = {
  min: 0,
  low: 0.1,
  medium: 0.25,
  high: 0.5,
  max: 0.95,
};

/** Anthropic rejects a thinking budget below this. */
const CLAUDE_MIN_BUDGET = 1024;
/** OpenRouter's ceiling on the Anthropic thinking budget. */
const CLAUDE_MAX_BUDGET = 128000;
/** Anthropic requires streaming past this, so a blocking request cannot ask for more. */
const CLAUDE_MAX_BUDGET_BLOCKING = 21333;

/**
 * The thinking budget to buy for a Claude model, or null to leave thinking off.
 *
 * `auto` returns null and Claude simply does not think — Anthropic's own default. That keeps
 * the effort selector honest as an on/off switch: nobody starts paying for thinking they did
 * not ask for, and the "auto sends nothing" rule holds on this path too.
 */
export function claudeThinkingBudget(
  responseTokens: number,
  preset: Preset,
  stream: boolean,
): number | null {
  const effort = preset.reasoning_effort;
  if (!effort || effort === 'auto') return null;

  const ratio = CLAUDE_BUDGET_RATIO[effort];
  if (ratio === undefined) return null;

  const budget = Math.max(Math.floor(responseTokens * ratio), CLAUDE_MIN_BUDGET);
  return Math.min(budget, stream ? CLAUDE_MAX_BUDGET : CLAUDE_MAX_BUDGET_BLOCKING);
}

/** Samplers Anthropic will not take once thinking is on. The last three it never took. */
const CLAUDE_THINKING_CONFLICTS = [
  'temperature',
  'top_p',
  'top_k',
  'min_p',
  'top_a',
  'repetition_penalty',
];

/** The reply allowance Claude's thinking budget is sized from and added to. */
export function claudeReplyTokens(cap: number | null): number {
  return cap ?? CLAUDE_UNCAPPED_REPLY;
}

export function buildRequestBody(request: GenerationRequest): ChatCompletionBody {
  const { messages, preset, connection, stream } = request;
  const descriptor = PROVIDERS[connection.provider];

  // Null sends no `max_tokens`, so nothing cuts the reply off (responseLength.ts).
  const cap = request.maxTokens !== undefined ? request.maxTokens : responseCap(preset);

  const body: ChatCompletionBody = {
    model: connection.model,
    messages,
    stream,
    temperature: preset.temperature ?? 1,
    top_p: preset.top_p ?? 1,
  };
  if (cap !== null) body.max_tokens = cap;

  // Off the neutral 0 or absent: both mean the key does not travel. Negative penalties are
  // real settings and still go out.
  if (preset.frequency_penalty) body.frequency_penalty = preset.frequency_penalty;
  if (preset.presence_penalty) body.presence_penalty = preset.presence_penalty;

  // Absent, not empty. An empty array is a validation error on several backends.
  if (request.stop?.length) body.stop = request.stop;

  // Zero is a real seed; -1 is SillyTavern's "unset" sentinel.
  const seed = preset.seed;
  if (typeof seed === 'number' && seed >= 0) body.seed = seed;

  // Multi-choice completion. Extra completions come back as extra swipes, so the number
  // asked for is the caller's `completions`, never `preset.n` read from here: a summary
  // runs on the user's preset and must keep asking for exactly one.
  //
  // 1 sends nothing rather than `n: 1`. The default is universal, and a plain endpoint
  // that rejects unknown keys should not meet one it never needed.
  const completions = request.completions;
  if (typeof completions === 'number' && completions > 1) {
    body.n = Math.floor(completions);
  }

  if (descriptor.supportsExtraSamplers) {
    // These four are OpenRouter-only among OpenAI-compatible sources, and each ships only
    // when it is off its neutral value: OpenRouter forwards samplers to the upstream
    // provider, and some upstreams reject a field they do not implement even at its default.
    if (preset.top_k) body.top_k = preset.top_k;
    if (preset.min_p) body.min_p = preset.min_p;
    if (preset.top_a) body.top_a = preset.top_a;
    if (preset.repetition_penalty && preset.repetition_penalty !== 1) {
      body.repetition_penalty = preset.repetition_penalty;
    }
  }

  if (descriptor.supportsRouting) {
    const routing = connection.routing;

    if (routing?.order?.length || routing?.quantizations?.length) {
      const provider: Record<string, unknown> = {};
      if (routing.order?.length) {
        provider.order = routing.order;
        provider.allow_fallbacks = routing.allow_fallbacks ?? true;
      }
      if (routing.quantizations?.length) provider.quantizations = routing.quantizations;
      body.provider = provider;
    }

    if (routing?.middleOut) body.transforms = ['middle-out'];
  }

  const reasoningEffort = resolveReasoningEffort(preset);
  const googleGemini =
    connection.provider === 'custom' &&
    isGoogleAiStudioEndpoint(connection.baseUrl) &&
    isGeminiModel(connection.model);

  if (connection.provider === 'openrouter') {
    const reasoning: Record<string, unknown> = { exclude: connection.showReasoning === false };

    // Anthropic ignores a bare `{exclude}` and no longer honours the `:thinking` suffix — an
    // explicit budget is the only switch. We size it here rather than sending `effort`, which
    // OpenRouter would turn into a budget we cannot see: `max_tokens` has to clear that number,
    // so guessing at their ratios would be the only alternative.
    //
    // The one place a number has to travel when nothing caps the reply: the budget must fit
    // under `max_tokens`, so an uncapped reply gets CLAUDE_UNCAPPED_REPLY on top of it.
    const replyTokens = claudeReplyTokens(cap);
    const claudeBudget = isAnthropicModel(connection.model)
      ? claudeThinkingBudget(replyTokens, preset, stream)
      : null;

    if (claudeBudget !== null) {
      reasoning.max_tokens = claudeBudget;
      // On top of the reply rather than carved out of it: the reply keeps the length the user
      // asked for, and `max_tokens` clears the budget by construction.
      body.max_tokens = replyTokens + claudeBudget;
      // Anthropic rejects temperature/top_p/top_k alongside thinking, and the other three it
      // never accepted at all. Deleted here, after the sampler block above has written them.
      for (const key of CLAUDE_THINKING_CONFLICTS) delete body[key];
    } else if (reasoningEffort) {
      reasoning.effort = reasoningEffort;
    }

    body.reasoning = reasoning;
    // OpenRouter's own usage flag. It does not accept OpenAI's stream_options.
    if (reportsUsage(connection)) body.usage = { include: true };
  } else {
    if (googleGemini) {
      // Google accepts either its custom thinking_config or the compatibility layer's
      // reasoning_effort, never both. Use the native shape here so the same toggle controls
      // thought summaries and the effort selector still controls thinking depth.
      body.extra_body = {
        google: {
          thinking_config: googleThinkingConfig(
            connection.model,
            reasoningEffort,
            connection.showReasoning !== false,
          ),
        },
      };
    } else if (reasoningEffort) {
      body.reasoning_effort = reasoningEffort;
    }

    if (reportsUsage(connection) && stream) body.stream_options = { include_usage: true };
  }

  return body;
}

/** Normalise a /models response. OpenRouter and OpenAI report the same envelope. */
export function parseModelList(payload: unknown): ProviderModel[] {
  if (!payload || typeof payload !== 'object') return [];
  const data = (payload as { data?: unknown }).data;
  if (!Array.isArray(data)) return [];

  return data
    .map((entry): ProviderModel | null => {
      if (!entry || typeof entry !== 'object') return null;
      const model = entry as Record<string, unknown>;
      const id = typeof model.id === 'string' ? model.id : null;
      if (!id) return null;

      const pricing = (model.pricing ?? {}) as Record<string, unknown>;
      const result: ProviderModel = {
        id,
        name: typeof model.name === 'string' ? model.name : id,
      };

      if (typeof model.context_length === 'number') result.contextLength = model.context_length;
      if (Array.isArray(model.supported_parameters)) {
        result.supportedParameters = model.supported_parameters.filter(
          (entry): entry is string => typeof entry === 'string',
        );
      }
      const prompt = Number(pricing.prompt);
      const completion = Number(pricing.completion);
      const cacheRead = Number(pricing.input_cache_read);
      const cacheWrite = Number(pricing.input_cache_write);
      if (Number.isFinite(prompt)) result.promptPrice = prompt;
      if (Number.isFinite(completion)) result.completionPrice = completion;
      if (Number.isFinite(cacheRead)) result.cacheReadPrice = cacheRead;
      if (Number.isFinite(cacheWrite)) result.cacheWritePrice = cacheWrite;

      return result;
    })
    .filter((model): model is ProviderModel => model !== null);
}
