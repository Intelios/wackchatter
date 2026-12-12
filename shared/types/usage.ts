/**
 * The usage log.
 *
 * One record per generation, appended as JSONL to a file in the home directory rather
 * than inside the library. The library moves (see location.ts) and may sit in a synced
 * folder; a reader outside this app cannot follow it there, and should not have to open
 * chats.db to answer "what did today cost". Monthly per-process segments under ~/.wackchatter/usage/v2 retain the ledger indefinitely.
 *
 * The wire shape is snake_case and versioned because it is read by another program.
 * `UsageReport` — what the browser posts — stays camelCase like the rest of our API, and
 * the server translates. Only the server knows which connection a request actually used,
 * so `provider` is filled in there and never sent by the client.
 */

/** Which part of the app made the request. */
export type UsageFeature =
  | 'chat'
  | 'summary'
  | 'memory'
  | 'cocreator'
  | 'cocreatorSideChat'
  | 'presetCocreator'
  | 'presetTest'
  | 'arena'
  | 'persona'
  /** A message written as the user for the composer. Billed like any other generation. */
  | 'impersonate'
  /** A "Previously on…" recap. Read in an overlay; produces no swipe. */
  | 'recap';

export const USAGE_FEATURES: readonly UsageFeature[] = [
  'chat',
  'summary',
  'memory',
  'cocreator',
  'cocreatorSideChat',
  'presetCocreator',
  'presetTest',
  'arena',
  'persona',
  'impersonate',
  'recap',
];

export function isUsageFeature(value: unknown): value is UsageFeature {
  return typeof value === 'string' && (USAGE_FEATURES as readonly string[]).includes(value);
}

/** What the browser reports. The server resolves `provider` and writes the record. */
export interface UsageReport {
  /** Stable UUID minted for this generation and shared with its stored swipe. */
  id: string;
  /** ISO 8601. When the generation settled, not when it started. */
  ts: string;
  feature: UsageFeature;
  /** Chat id, arena round id, or co-creator session id. Absent where there is no run. */
  sessionId?: string;
  character?: string;
  connectionId?: string;
  model: string;
  /**
   * Prompt tokens with cached reads and writes already subtracted, so input and both cache
   * columns never double-count. When the provider reported no usage this is measured from the request
   * (and the record is `estimated`) rather than left at zero, so an input-heavy
   * generation is never logged as nothing just because its endpoint kept quiet.
   */
  inputTokens: number;
  outputTokens: number;
  /** Thinking tokens. A subset of `outputTokens`, reported for visibility only. */
  reasoningTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  /** What the provider billed, in US dollars, when it said (OpenRouter). Never estimated. */
  costUsd?: number;
  durationMs: number;
  ttftMs?: number;
  /**
   * True when any count is our tokenizer's guess rather than the provider's — a partly
   * estimated record is never priced as if it were measured.
   */
  estimated: boolean;
  /** True when the user stopped the generation. It was still generated, and still billed. */
  outcome?: 'completed' | 'failed' | 'cancelled' | 'unknown';
  aborted: boolean;
}

/** One retained v2 ledger record. */
export interface UsageRecord {
  v: 2;
  library_id: string;
  provider_name?: string;
  outcome: 'completed' | 'failed' | 'cancelled' | 'unknown';
  id: string;
  ts: string;
  feature: UsageFeature;
  session_id?: string;
  character?: string;
  provider?: string;
  connection_id?: string;
  model: string;
  input_tokens: number;
  output_tokens: number;
  reasoning_tokens: number;
  cache_read_tokens: number;
  /** Tokens written to an explicit provider cache; 0 when absent or not reported. */
  cache_write_tokens: number;
  /**
   * What the provider billed for this generation, in US dollars, when it reported it
   * (OpenRouter's `usage.cost`). Absent otherwise — never computed from prices here.
   */
  cost_usd?: number;
  duration_ms: number;
  ttft_ms?: number;
  estimated: boolean;
  aborted: boolean;
}

/** Where the log and the library pointer live. Joined onto the home directory. */
export const USAGE_DIR_NAME = '.wackchatter';
export const USAGE_LOG_NAME = 'usage.jsonl';
export const LIBRARY_POINTER_NAME = 'library.json';

/** Legacy v1 rotation threshold, retained for migration tests only. v2 never rotates away history. */
export const USAGE_LOG_MAX_BYTES = 5 * 1024 * 1024;
