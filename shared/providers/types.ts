/**
 * Provider definitions.
 *
 * Two providers only: a generic OpenAI-compatible endpoint and OpenRouter. SillyTavern
 * carries around twenty-six, and the difference between them is almost entirely which
 * subset of samplers each accepts — a table, not a code path per provider.
 *
 * Connection settings live in our own settings.json, never in a preset. A preset's own
 * connection keys (custom_url, openrouter_model, chat_completion_source) round-trip
 * untouched but are never read, so switching preset changes prompts and samplers without
 * silently repointing you at a different server.
 */

import type { ApiMessage } from '../types/chat.ts';
import type { Preset } from '../types/preset.ts';

/** OpenAI-compatible client tool call, accumulated before local execution. */
export interface ProviderToolCall {
  id: string;
  type: 'function';
  function: { name: string; arguments: string };
  /** Opaque provider state, including Google's required thought signature. Echo unchanged. */
  extra_content?: Record<string, unknown>;
}

export type ProviderId = 'custom' | 'openrouter';

export const PROVIDER_REASONING_FIELDS = [
  'reasoning_content',
  'reasoning',
  'reasoning_text',
] as const;
/** Original API fields, kept apart from the display's merged/inline thought text. */
export type ProviderReasoningFields = Partial<
  Record<(typeof PROVIDER_REASONING_FIELDS)[number], string>
>;

/** Requested model and endpoint that own opaque reasoning/signature state. Never credentials. */
export interface ProviderReplaySource {
  connectionId: string;
  modelId: string;
  provider: ProviderId;
  baseUrl: string;
}

/** OpenRouter's provider-routing preferences. */
export interface OpenRouterRouting {
  /** Provider names in preference order. Sent as `provider.order`. */
  order?: string[];
  /** Whether OpenRouter may fall back outside `order`. Nested inside `provider`. */
  allow_fallbacks?: boolean;
  quantizations?: string[];
  /** Allow middle-out transform when the prompt exceeds the model's context. */
  middleOut?: boolean;
}

/**
 * An endpoint: where requests go and how they are shaped. Deliberately without a model —
 * models are chosen per slot as a `ModelRef` (`shared/models/`), so picking one never
 * rewrites the connection and no slot can spring back to a model another slot left there.
 */
export interface ConnectionSettings {
  provider: ProviderId;
  /** Base URL with no trailing slash and no /chat/completions suffix. */
  baseUrl: string;
  routing?: OpenRouterRouting;
  /** Extra headers the user configured. Merged last, so they can override ours. */
  headers?: Record<string, string>;
  /**
   * Ask the provider to report real token usage. An explicit value is the user's choice;
   * unset means on for the first-party APIs known to accept it and off for every other
   * endpoint (`reportsUsage`), because some OpenAI-compatible proxies reject unknown
   * top-level keys, the same way they reject an empty `stop` array.
   */
  reportUsage?: boolean;
  /** Request reasoning/thinking text from models that produce it. */
  showReasoning?: boolean;
}

/**
 * A saved connection: wire settings plus identity.
 *
 * `id` is an opaque uuid and `name` is an editable field — the persona rule, not the
 * lorebook one. Nothing references a connection by name (transcripts record provider
 * and model per reply), so a rename is a plain field edit and the id never has to be
 * shown. API keys key off the id too, so each connection's key is its own.
 *
 * The list of connections is mutated only through the server's per-connection
 * endpoints, never by sending the whole array — the character-book rule, for the
 * same reason: a stale tab must not be able to write a mass deletion.
 */
export interface Connection extends ConnectionSettings {
  id: string;
  name: string;
}

/**
 * A saved connection bound to one model: what a generation actually runs on. Built only by
 * resolving a `ModelRef` (`resolveModel`), never stored. `id` stays the connection's id, so
 * the server-side key lookup and the usage log need nothing new.
 */
export interface ResolvedModel extends Connection {
  model: string;
}

export interface GenerationRequest {
  messages: ApiMessage[];
  preset: Preset;
  connection: ConnectionSettings & { model: string };
  stream: boolean;
  /**
   * Overrides the preset's reply cap: a number caps the reply, `null` sends no cap. Absent,
   * the preset decides (`responseCap`).
   */
  maxTokens?: number | null;
  stop?: string[];
  /**
   * How many completions to ask for. Opt-in per request rather than read from `preset.n`,
   * because utility generations — summaries above all — share the user's preset but would
   * pay for alternates they immediately discard. Absent or 1 sends no `n` at all.
   */
  completions?: number;
}

/** The body posted to a chat-completions endpoint. Deliberately open — providers differ. */
export type ChatCompletionBody = Record<string, unknown>;

export interface ProviderDescriptor {
  id: ProviderId;
  label: string;
  defaultBaseUrl: string;
  /** Whether top_k / min_p / top_a / repetition_penalty may be sent. */
  supportsExtraSamplers: boolean;
  supportsRouting: boolean;
  /** Whether the endpoint exposes a listable model catalogue. */
  supportsModelList: boolean;
  requiresKey: boolean;
}

export const PROVIDERS: Record<ProviderId, ProviderDescriptor> = {
  custom: {
    id: 'custom',
    label: 'OpenAI-compatible',
    defaultBaseUrl: 'https://api.openai.com/v1',
    supportsExtraSamplers: false,
    supportsRouting: false,
    supportsModelList: true,
    // Local servers (llama.cpp, KoboldCpp, LM Studio) take no key at all.
    requiresKey: false,
  },
  openrouter: {
    id: 'openrouter',
    label: 'OpenRouter',
    defaultBaseUrl: 'https://openrouter.ai/api/v1',
    supportsExtraSamplers: true,
    supportsRouting: true,
    supportsModelList: true,
    requiresKey: true,
  },
};

export const PROVIDER_IDS = Object.keys(PROVIDERS) as ProviderId[];

export function isProviderId(value: unknown): value is ProviderId {
  return typeof value === 'string' && value in PROVIDERS;
}

/** A model as offered by the provider's /models endpoint. */
export interface ProviderModel {
  id: string;
  name: string;
  contextLength?: number;
  /** USD per token, as OpenRouter reports it. */
  promptPrice?: number;
  completionPrice?: number;
  cacheReadPrice?: number;
  /** Default five-minute explicit-cache write price, when the catalogue provides one. */
  cacheWritePrice?: number;
  /** OpenRouter capability catalogue. Absent on generic OpenAI-compatible endpoints. */
  supportedParameters?: string[];
}

export const DEFAULT_CONNECTION: ConnectionSettings = {
  provider: 'custom',
  baseUrl: PROVIDERS.custom.defaultBaseUrl,
  showReasoning: true,
};
