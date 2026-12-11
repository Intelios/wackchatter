/**
 * Server-sent event parsing and delta accumulation.
 *
 * The server pipes the provider's stream through untouched, so this is where the wire
 * format is actually understood. Both halves are pure and incremental:
 *
 *  - `createSseParser` handles framing. Network chunks split anywhere, including mid-JSON
 *    and mid-frame-separator, so it buffers until it sees a real terminator.
 *  - `createStreamAccumulator` handles semantics, and returns the FULL accumulated text
 *    on every frame rather than the delta. That is what makes a throttled UI safe: a
 *    consumer assigns instead of appending, so dropping frames can never lose content.
 */

import {
  PROVIDER_REASONING_FIELDS,
  type ProviderReasoningFields,
  type ProviderToolCall,
} from './types.ts';

export interface SseFrame {
  event?: string;
  data: string;
}

export interface SseParser {
  push(chunk: string): SseFrame[];
  /** Emit anything left in the buffer at end-of-stream. */
  flush(): SseFrame[];
}

/** Frame separator: blank line in any of the three line-ending conventions. */
const FRAME_SEPARATOR = /\r\n\r\n|\r\r|\n\n/;
const LINE_SEPARATOR = /\r\n|\r|\n/;

function parseBlock(block: string): SseFrame | null {
  let event: string | undefined;
  const data: string[] = [];

  for (const line of block.split(LINE_SEPARATOR)) {
    if (!line) continue;
    // A line starting with ':' is a comment. OpenRouter sends ": OPENROUTER PROCESSING"
    // as a keepalive; treating it as a malformed frame kills the stream.
    if (line.startsWith(':')) continue;

    const colon = line.indexOf(':');
    const field = colon === -1 ? line : line.slice(0, colon);
    // A single space after the colon is part of the framing, not the value.
    const raw = colon === -1 ? '' : line.slice(colon + 1);
    const value = raw.startsWith(' ') ? raw.slice(1) : raw;

    if (field === 'data') data.push(value);
    else if (field === 'event') event = value;
  }

  // A block with no data field carries nothing — comments and keepalives land here.
  if (data.length === 0) return null;

  const frame: SseFrame = { data: data.join('\n') };
  if (event !== undefined) frame.event = event;
  return frame;
}

export function createSseParser(): SseParser {
  let buffer = '';

  return {
    push(chunk: string): SseFrame[] {
      buffer += chunk;
      const frames: SseFrame[] = [];

      while (true) {
        const match = FRAME_SEPARATOR.exec(buffer);
        if (!match) break;

        const block = buffer.slice(0, match.index);
        buffer = buffer.slice(match.index + match[0].length);

        const frame = parseBlock(block);
        if (frame) frames.push(frame);
      }

      return frames;
    },

    flush(): SseFrame[] {
      if (!buffer.trim()) {
        buffer = '';
        return [];
      }
      const frame = parseBlock(buffer);
      buffer = '';
      return frame ? [frame] : [];
    },
  };
}

// ---------------------------------------------------------------------------
// Accumulation
// ---------------------------------------------------------------------------

export interface StreamUsage {
  prompt_tokens?: number;
  completion_tokens?: number;
  total_tokens?: number;
  /**
   * Prompt tokens served from the provider's cache. OpenAI counts these *inside*
   * `prompt_tokens`, so anything that bills cache separately has to subtract them.
   */
  cached_tokens?: number;
  /** Prompt tokens written to an explicit provider cache. Part of `prompt_tokens`. */
  cache_write_tokens?: number;
  /** Thinking tokens. Part of `completion_tokens`, never additional to it. */
  reasoning_tokens?: number;
  /**
   * What the provider billed for the request, in US dollars: OpenRouter's `usage.cost`
   * (its credits are dollars), plus the upstream inference cost when the user brought their
   * own key and OpenRouter's `cost` is only its fee. Exact where token prices are not:
   * one-hour cache writes, tiers and discounts are all already in it.
   */
  cost?: number;
}

/** One completion. With `n: 1` — the overwhelming case — there is only ever the first. */
export interface StreamChoice {
  /** The FULL text so far, never a delta. */
  content: string;
  reasoning: string;
  reasoningFields?: ProviderReasoningFields;
  finishReason: string | null;
  toolCalls?: ProviderToolCall[];
  reasoningDetails?: unknown[];
  extraContent?: Record<string, unknown>;
}

export interface StreamState {
  /** The FULL text so far, never a delta. Always choice 0 — the reply on screen. */
  content: string;
  reasoning: string;
  /** Exact explicit fields for provider replay, separate from display reasoning. */
  reasoningFields?: ProviderReasoningFields;
  finishReason: string | null;
  model?: string;
  /**
   * The provider's response id. Kept because it is the only handle on a generation that
   * outlives the request — usage reporting joins on it.
   */
  id?: string;
  /**
   * Stable identity for this generation: `id` when the provider gave one, otherwise a
   * uuid minted before the request. Assigned by the transport (src/lib/generation.ts), not by
   * the parser, because only the transport knows a request was made at all — a body
   * parsed straight out of a fixture has no generation behind it.
   */
  generationId?: string;
  usage?: StreamUsage;
  done: boolean;
  /** Set when the provider reported an error inside an otherwise-200 stream. */
  error?: string;
  /** Complete OpenAI-compatible calls requested by the first completion. */
  toolCalls?: ProviderToolCall[];
  /** Opaque provider reasoning blocks echoed unchanged into a following tool request. */
  reasoningDetails?: unknown[];
  /** Opaque message-level provider state, returned on the next assistant message. */
  extraContent?: Record<string, unknown>;
  /**
   * Completions AFTER the first, in provider index order. Absent unless `n > 1` was both
   * asked for and honoured, so every existing consumer sees exactly what it saw before.
   *
   * Entries may be blank: a provider is free to return fewer completions than requested,
   * and gaps are filled rather than renumbered so an index always means the same choice.
   * Callers that turn these into something durable are expected to drop the empty ones.
   */
  alternates?: StreamChoice[];
}

export interface StreamAccumulator {
  /** Returns the new full state if the frame changed anything, else null. */
  push(frame: SseFrame): StreamState | null;
  snapshot(): StreamState;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Pull an error message out of the several shapes providers use for it. */
export function extractError(payload: unknown): string | null {
  return readError(payload, 0);
}

function readError(payload: unknown, depth: number): string | null {
  if (depth > 3) return null;
  // Google's streaming endpoint can return an array of error objects.
  if (Array.isArray(payload)) {
    for (const entry of payload) {
      const message = readError(entry, depth + 1);
      if (message) return message;
    }
    return null;
  }
  const root = asRecord(payload);
  if (!root) return null;

  const error = root.error;
  if (typeof error === 'string') return error;

  const record = asRecord(error);
  const message =
    record && typeof record.message === 'string'
      ? record.message
      : typeof root.message === 'string' && root.error !== undefined
        ? root.message
        : null;
  // Gateways often hide Google's actual rejection behind "Provider returned error".
  const raw = asRecord(record?.metadata)?.raw;
  let detail: string | null = null;
  if (typeof raw === 'string') {
    try {
      detail = readError(JSON.parse(raw), depth + 1);
    } catch {
      detail = raw.trim().slice(0, 500) || null;
    }
  } else if (raw) {
    detail = readError(raw, depth + 1);
  }
  return detail && message && detail !== message ? `${message}: ${detail}` : (detail ?? message);
}

function readUsage(value: unknown): StreamUsage | undefined {
  const usage = asRecord(value);
  if (!usage) return undefined;

  const result: StreamUsage = {};
  if (typeof usage.prompt_tokens === 'number') result.prompt_tokens = usage.prompt_tokens;
  if (typeof usage.completion_tokens === 'number') {
    result.completion_tokens = usage.completion_tokens;
  }
  if (typeof usage.total_tokens === 'number') result.total_tokens = usage.total_tokens;

  // Nested detail objects. Absent from plenty of OpenAI-compatible backends, so every
  // read is guarded rather than assumed.
  const promptDetails = asRecord(usage.prompt_tokens_details);
  if (promptDetails && typeof promptDetails.cached_tokens === 'number') {
    result.cached_tokens = promptDetails.cached_tokens;
  }
  if (promptDetails && typeof promptDetails.cache_write_tokens === 'number') {
    result.cache_write_tokens = promptDetails.cache_write_tokens;
  }
  const completionDetails = asRecord(usage.completion_tokens_details);
  if (completionDetails && typeof completionDetails.reasoning_tokens === 'number') {
    result.reasoning_tokens = completionDetails.reasoning_tokens;
  }
  foldUnreportedOutput(result);
  const cost = readCost(usage);
  if (cost !== undefined) result.cost = cost;
  return Object.keys(result).length ? result : undefined;
}

/**
 * Output a provider billed but left out of `completion_tokens`. `total_tokens` is prompt
 * plus completion, so any excess is generated tokens the completion count skipped: Google's
 * OpenAI-compatible layer reports a Gemini model's thinking only there (measured: prompt
 * 40, completion 4, total 248). It is billed as output, so it joins `completion_tokens` and
 * is counted as reasoning, keeping reasoning a part of the completion, never beside it.
 */
function foldUnreportedOutput(result: StreamUsage): void {
  const { prompt_tokens: prompt, completion_tokens: completion, total_tokens: total } = result;
  if (prompt === undefined || completion === undefined || total === undefined) return;
  const unreported = total - prompt - completion;
  if (unreported <= 0) return;
  result.completion_tokens = completion + unreported;
  result.reasoning_tokens = Math.max(result.reasoning_tokens ?? 0, unreported);
}

function dollars(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : undefined;
}

function readCost(usage: Record<string, unknown>): number | undefined {
  const cost = dollars(usage.cost);
  if (cost === undefined) return undefined;
  const upstream =
    usage.is_byok === true
      ? dollars(asRecord(usage.cost_details)?.upstream_inference_cost)
      : undefined;
  return upstream === undefined ? cost : cost + upstream;
}

/**
 * An upper bound on how many completions a stream may open.
 *
 * Purely a guard against a malformed `index` allocating an unbounded array; no provider
 * offers anything near it, and the UI asks for far fewer.
 */
const MAX_CHOICES = 64;

interface AccumulatedChoice extends StreamChoice {
  /** The provider's raw content, before Google inline thought tags are separated. */
  rawContent: string;
  /** Reasoning delivered in a dedicated OpenAI-compatible field. */
  explicitReasoning: string;
  toolCallsMutable: ProviderToolCall[];
  reasoningDetailsMutable: unknown[];
}

/** Google has historically represented thought summaries as inline XML in this endpoint. */
const INLINE_THOUGHT_TAG = /<\/?(?:thought|thinking|think)\s*>/gi;

function splitInlineThoughts(value: string): { content: string; reasoning: string } {
  let content = '';
  let reasoning = '';
  let inThought = false;
  let cursor = 0;

  for (const match of value.matchAll(INLINE_THOUGHT_TAG)) {
    const index = match.index ?? cursor;
    const piece = value.slice(cursor, index);
    if (inThought) reasoning += piece;
    else content += piece;

    const tag = match[0];
    const closing = tag.startsWith('</');
    if (closing !== inThought) {
      // An unexpected close/open tag is ordinary model text. This avoids swallowing a
      // literal tag in a normal answer while still handling Google's paired form.
      if (inThought) reasoning += tag;
      else content += tag;
    } else {
      inThought = !closing;
    }
    cursor = index + tag.length;
  }

  const tail = value.slice(cursor);
  if (inThought) reasoning += tail;
  else content += tail;
  return { content, reasoning };
}

function blankChoice(rawContent = ''): AccumulatedChoice {
  const split = splitInlineThoughts(rawContent);
  return {
    content: split.content,
    reasoning: split.reasoning,
    finishReason: null,
    rawContent,
    explicitReasoning: '',
    toolCallsMutable: [],
    reasoningDetailsMutable: [],
  };
}

function publicChoice(choice: AccumulatedChoice): StreamChoice {
  const result: StreamChoice = {
    content: choice.content,
    reasoning: choice.reasoning,
    finishReason: choice.finishReason,
  };
  if (choice.reasoningFields) result.reasoningFields = { ...choice.reasoningFields };
  if (choice.toolCallsMutable.length) result.toolCalls = structuredClone(choice.toolCallsMutable);
  if (choice.reasoningDetailsMutable.length) {
    result.reasoningDetails = structuredClone(choice.reasoningDetailsMutable);
  }
  if (choice.extraContent) result.extraContent = structuredClone(choice.extraContent);
  return result;
}

function appendToolCalls(choice: AccumulatedChoice, value: unknown): boolean {
  if (!Array.isArray(value)) return false;
  let changed = false;
  for (const raw of value) {
    const call = asRecord(raw);
    if (!call) continue;
    const index =
      typeof call.index === 'number' &&
      Number.isInteger(call.index) &&
      call.index >= 0 &&
      call.index < 64
        ? call.index
        : choice.toolCallsMutable.length;
    while (choice.toolCallsMutable.length <= index) {
      choice.toolCallsMutable.push({
        id: '',
        type: 'function',
        function: { name: '', arguments: '' },
      });
    }
    const target = choice.toolCallsMutable[index]!;
    if (typeof call.id === 'string' && call.id) {
      target.id = target.id || call.id;
      changed = true;
    }
    const extraContent = asRecord(call.extra_content);
    if (extraContent) {
      target.extra_content = { ...target.extra_content, ...structuredClone(extraContent) };
      changed = true;
    }
    const fn = asRecord(call.function);
    if (fn) {
      if (typeof fn.name === 'string' && fn.name) {
        target.function.name += fn.name;
        changed = true;
      }
      if (typeof fn.arguments === 'string') {
        target.function.arguments += fn.arguments;
        changed = true;
      }
    }
  }
  return changed;
}

function appendExtraContent(choice: AccumulatedChoice, value: unknown): boolean {
  const extraContent = asRecord(value);
  if (!extraContent) return false;
  // Signatures are opaque complete values, never text fragments to concatenate.
  choice.extraContent = { ...choice.extraContent, ...structuredClone(extraContent) };
  return true;
}

function appendReasoningDetails(choice: AccumulatedChoice, value: unknown): boolean {
  if (!Array.isArray(value)) return false;
  let changed = false;
  for (const raw of value) {
    if (!isRecordValue(raw)) continue;
    const index =
      typeof raw.index === 'number' && Number.isInteger(raw.index) && raw.index >= 0
        ? raw.index
        : choice.reasoningDetailsMutable.length;
    const existing = choice.reasoningDetailsMutable[index];
    if (!isRecordValue(existing)) {
      choice.reasoningDetailsMutable[index] = structuredClone(raw);
      changed = true;
      continue;
    }
    for (const [key, incoming] of Object.entries(raw)) {
      if (['text', 'summary', 'data'].includes(key) && typeof incoming === 'string') {
        existing[key] = `${typeof existing[key] === 'string' ? existing[key] : ''}${incoming}`;
      } else if (incoming !== undefined && incoming !== null) {
        existing[key] = structuredClone(incoming);
      }
      changed = true;
    }
  }
  return changed;
}

function isRecordValue(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function appendContent(choice: AccumulatedChoice, text: string): void {
  choice.rawContent += text;
  const split = splitInlineThoughts(choice.rawContent);
  choice.content = split.content;
  choice.reasoning = choice.explicitReasoning + split.reasoning;
}

function appendReasoning(choice: AccumulatedChoice, text: string): void {
  choice.explicitReasoning += text;
  const split = splitInlineThoughts(choice.rawContent);
  choice.content = split.content;
  choice.reasoning = choice.explicitReasoning + split.reasoning;
}

function appendProviderReasoning(
  choice: AccumulatedChoice,
  source: Record<string, unknown>,
): boolean {
  let changed = false;
  for (const field of PROVIDER_REASONING_FIELDS) {
    const incoming = source[field];
    if (typeof incoming !== 'string') continue;
    choice.reasoningFields ??= {};
    const fields = choice.reasoningFields;
    fields[field] = (fields[field] ?? '') + incoming;
    changed = true;
  }
  // Preserve the display's existing preference, with reasoning_text as an additional
  // compatible alias. Mirror fields are never concatenated into the visible thought twice.
  const thought =
    typeof source.reasoning === 'string'
      ? source.reasoning
      : typeof source.reasoning_content === 'string'
        ? source.reasoning_content
        : typeof source.reasoning_text === 'string'
          ? source.reasoning_text
          : '';
  if (thought) appendReasoning(choice, thought);
  return changed;
}

/**
 * Which completion a chunk belongs to.
 *
 * Defaulting to 0 is what keeps single-choice streams working on proxies that omit
 * `index` entirely — the common case, and the one that must not regress.
 */
function choiceIndex(choice: Record<string, unknown>): number {
  const index = choice.index;
  return typeof index === 'number' && Number.isInteger(index) && index >= 0 && index < MAX_CHOICES
    ? index
    : 0;
}

/**
 * @param seed Existing text to build on. Used by `continue`, where the reply extends a
 *   message that already has content. It seeds choice 0 only: `continue` writes back into
 *   one existing swipe, so it never asks for alternates in the first place.
 */
export function createStreamAccumulator(seed = ''): StreamAccumulator {
  /**
   * Index-parallel with the provider's `choice.index`, which is the only stable handle on
   * which completion a chunk belongs to. Chunks for different choices interleave freely,
   * so taking `choices[0]` of each chunk — as this did while `n` was pinned to 1 — would
   * splice several replies into one.
   */
  const choices: AccumulatedChoice[] = [blankChoice(seed)];
  const state = {
    model: undefined as string | undefined,
    id: undefined as string | undefined,
    usage: undefined as StreamUsage | undefined,
    done: false,
    error: undefined as string | undefined,
  };

  function choiceAt(index: number): AccumulatedChoice {
    while (choices.length <= index) choices.push(blankChoice());
    return choices[index]!;
  }

  function snapshot(): StreamState {
    // A fresh object each time: consumers hold onto these across renders.
    const primary = choices[0]!;
    const result: StreamState = {
      content: primary.content,
      reasoning: primary.reasoning,
      finishReason: primary.finishReason,
      done: state.done,
      usage: state.usage ? { ...state.usage } : undefined,
    };
    if (state.model !== undefined) result.model = state.model;
    if (state.id !== undefined) result.id = state.id;
    if (state.error !== undefined) result.error = state.error;
    if (primary.reasoningFields) result.reasoningFields = { ...primary.reasoningFields };
    if (primary.toolCallsMutable.length) {
      result.toolCalls = structuredClone(primary.toolCallsMutable);
    }
    if (primary.reasoningDetailsMutable.length) {
      result.reasoningDetails = structuredClone(primary.reasoningDetailsMutable);
    }
    if (primary.extraContent) result.extraContent = structuredClone(primary.extraContent);
    if (choices.length > 1) result.alternates = choices.slice(1).map(publicChoice);
    return result;
  }

  return {
    snapshot,

    push(frame: SseFrame): StreamState | null {
      const data = frame.data.trim();
      if (!data) return null;

      if (data === '[DONE]') {
        if (state.done) return null;
        state.done = true;
        return snapshot();
      }

      let parsed: unknown;
      try {
        parsed = JSON.parse(data);
      } catch {
        // Not JSON. Providers occasionally emit stray keepalive text; ignoring it is
        // safer than aborting a working stream.
        return null;
      }

      // Some providers report failures inside a 200 response body mid-stream.
      const error = extractError(parsed);
      if (error) {
        state.error = error;
        state.done = true;
        return snapshot();
      }

      const root = asRecord(parsed);
      if (!root) return null;

      let changed = false;

      if (typeof root.model === 'string' && root.model !== state.model) {
        state.model = root.model;
        changed = true;
      }

      // Every chunk repeats the same id; first one wins and later ones are a no-op.
      if (typeof root.id === 'string' && root.id !== state.id) {
        state.id = root.id;
        changed = true;
      }

      const usage = readUsage(root.usage);
      if (usage) {
        state.usage = usage;
        changed = true;
      }

      // A final usage-only chunk has choices: [] — must not be treated as malformed.
      const incoming = Array.isArray(root.choices) ? root.choices : [];

      // Every choice in the chunk, not just the first: with `n > 1` a single chunk can
      // carry deltas for several completions at once.
      for (const entry of incoming) {
        const choice = asRecord(entry);
        if (!choice) continue;

        const target = choiceAt(choiceIndex(choice));
        const delta = asRecord(choice.delta);
        const message = asRecord(choice.message);

        // `delta` while streaming, `message` for a non-streamed body reaching this path.
        const text = delta
          ? typeof delta.content === 'string'
            ? delta.content
            : null
          : message && typeof message.content === 'string'
            ? message.content
            : null;

        if (text) {
          appendContent(target, text);
          changed = true;
        }

        const source = delta ?? message;
        if (source && appendProviderReasoning(target, source)) changed = true;

        if (source && appendToolCalls(target, source.tool_calls)) changed = true;
        if (source && appendReasoningDetails(target, source.reasoning_details)) changed = true;
        if (source && appendExtraContent(target, source.extra_content)) changed = true;

        const finishReason = readFinishReason(choice);
        if (finishReason !== null) {
          target.finishReason = finishReason;
          changed = true;
        }
      }

      return changed ? snapshot() : null;
    },
  };
}

/**
 * Whether a settled reply was cut short at its token limit.
 *
 * 'length' must reach the reader (`extra.truncated`): a reply stopped at `openai_max_tokens`
 * is visually identical to a complete one, so "should I press Continue?" is unanswerable
 * without it. Abort and failure mark their own truncation; this is the clean-settle path
 * that could otherwise end in a silent cut. A provider filter is the other silent cut, and
 * it is named separately (`isFilteredStop`) because there is nothing to continue.
 */
export function isLengthCutoff(finishReason: string | null | undefined): boolean {
  return finishReason === 'length';
}

/**
 * Whether the provider's own filter ended the reply.
 *
 * A filtered reply stops mid-sentence exactly like a token cut, and its tokens were billed
 * the same way — but continuing cannot help, because the content that was blocked is still
 * what the next request would carry. Gemini's OpenAI-compatible layer says
 * `content_filter` (sometimes with a detail suffix) and its native vocabulary — `SAFETY`,
 * `PROHIBITED_CONTENT`, `BLOCKLIST`, `SPII`, `RECITATION` — reaches us verbatim when a layer
 * forwards it instead of mapping it. Whichever arrives, it is named rather than mistaken
 * for a complete answer.
 */
export function isFilteredStop(finishReason: string | null | undefined): boolean {
  if (!finishReason) return false;
  const reason = finishReason.trim().toLowerCase();
  return (
    reason.startsWith('content_filter') ||
    // Anthropic's stop reason when its safety classifiers end a reply.
    reason === 'refusal' ||
    reason === 'safety' ||
    reason === 'prohibited_content' ||
    reason === 'blocklist' ||
    reason === 'spii' ||
    reason === 'recitation'
  );
}

/**
 * Whether the provider ended the reply because something failed upstream. OpenRouter turns a
 * provider failure partway through a reply into `finish_reason: 'error'`, sometimes with no
 * error object, and the text before it is all there is: never a complete answer.
 */
export function isErrorStop(finishReason: string | null | undefined): boolean {
  return finishReason?.trim().toLowerCase() === 'error';
}

/** What the reader is told when a reply ends in `isErrorStop`. */
export const ERROR_STOP_MESSAGE = 'The provider hit an error partway through the reply.';

/**
 * A choice's finish reason. OpenRouter normalises the provider's own reason and keeps the
 * original as `native_finish_reason`; when only the native one names a filter (a Claude
 * refusal can arrive as a plain stop), the native one is what the reader needs to see.
 */
function readFinishReason(choice: Record<string, unknown>): string | null {
  const reason = typeof choice.finish_reason === 'string' ? choice.finish_reason : null;
  const native =
    typeof choice.native_finish_reason === 'string' ? choice.native_finish_reason : null;
  if (native && isFilteredStop(native) && !isFilteredStop(reason)) return native;
  return reason;
}

/** Turn a non-streamed completion body into the same shape. */
export function parseCompletion(body: unknown, seed = ''): StreamState {
  const state: StreamState = {
    content: seed,
    reasoning: '',
    finishReason: null,
    done: true,
  };

  const error = extractError(body);
  if (error) {
    state.error = error;
    return state;
  }

  const root = asRecord(body);
  if (!root) return state;

  if (typeof root.model === 'string') state.model = root.model;
  if (typeof root.id === 'string') state.id = root.id;
  const usage = readUsage(root.usage);
  if (usage) state.usage = usage;

  const entries = Array.isArray(root.choices) ? root.choices : [];
  if (!entries.length) return state;

  // Array order, unlike the streaming path: a complete body arrives in one piece and is
  // already in index order, so there is nothing to interleave and no gap to fill.
  const parsed = entries.map((entry): AccumulatedChoice => {
    const choice = asRecord(entry);
    const result = blankChoice();
    if (!choice) return result;

    const message = asRecord(choice.message);
    if (message) {
      if (typeof message.content === 'string') appendContent(result, message.content);
      appendProviderReasoning(result, message);
      appendToolCalls(result, message.tool_calls);
      appendReasoningDetails(result, message.reasoning_details);
      appendExtraContent(result, message.extra_content);
    }
    const finishReason = readFinishReason(choice);
    if (finishReason !== null) result.finishReason = finishReason;
    return result;
  });

  const primary = parsed[0]!;
  // `+=` keeps the seed in front, for a non-streamed continue.
  state.content += primary.content;
  state.reasoning = primary.reasoning;
  if (primary.reasoningFields) state.reasoningFields = { ...primary.reasoningFields };
  state.finishReason = primary.finishReason;
  if (primary.toolCallsMutable.length) state.toolCalls = structuredClone(primary.toolCallsMutable);
  if (primary.reasoningDetailsMutable.length) {
    state.reasoningDetails = structuredClone(primary.reasoningDetailsMutable);
  }
  if (primary.extraContent) state.extraContent = structuredClone(primary.extraContent);
  if (parsed.length > 1) state.alternates = parsed.slice(1).map(publicChoice);

  return state;
}
