import type { CompactionState } from '../cocreator/compaction.ts';
import type { ModelRef } from '../models/slots.ts';
import type { JsonPatchOperation, PresetDiffEntry } from '../preset-cocreator/patch.ts';
import type {
  ChatCompletionBody,
  ProviderReasoningFields,
  ProviderReplaySource,
  ProviderToolCall,
} from '../providers/types.ts';
import type { WorldInfoSource } from '../worldinfo/activate.ts';
import type { CardDataV2 } from './card.ts';
import type { ApiMessage, ChatMessage, MacroVariableMap, Persona } from './chat.ts';
import type { Preset } from './preset.ts';
import type { RegexScript } from './regex.ts';
import type { WorldInfoSettings } from './worldinfo.ts';

/** One visible design-conversation item, including the provider's tool loop. */
export interface PresetCocreatorMessage {
  id: string;
  role: 'user' | 'assistant' | 'tool' | 'report';
  content: string;
  created: number;
  /** App-generated continuation text, not words to quote as the user's original brief. */
  appAction?: 'continue';
  /** Links assistant tool calls to their durable draft operation ids after interruption. */
  turnId?: string;
  reasoning?: string;
  /** Exact API thought fields; display reasoning can also contain inline thoughts. */
  reasoningFields?: ProviderReasoningFields;
  /** Present even when usage reporting is off; provider state belongs to this source. */
  providerSource?: ProviderReplaySource;
  reasoningDetails?: unknown[];
  /** Opaque provider metadata to preserve when replaying the assistant message. */
  extraContent?: Record<string, unknown>;
  incomplete?: 'length' | 'stopped' | 'error' | 'filtered';
  /** Retained for inspection, never executed or sent as pending tool calls. */
  incompleteToolCalls?: ProviderToolCall[];
  analysisOnly?: boolean;
  toolCalls?: ProviderToolCall[];
  toolCallId?: string;
  toolName?: string;
  report?: PresetTestReport;
  batch?: PresetTestBatch;
  comparison?: PresetComparison;
  /** The provider's token count for this reply, kept for the session's cost. */
  usage?: {
    connectionId: string;
    model: string;
    inputTokens: number;
    outputTokens: number;
    cacheReadTokens?: number;
    cacheWriteTokens?: number;
    /**
     * Set when the writes went to the one-hour cache, which costs twice the input price
     * rather than the catalogue's five-minute write price. Absent means five minutes —
     * every reply recorded before the Co-Creator moved to an hour.
     */
    cacheWriteTtl?: '1h';
  };
}

export type PresetComparisonSource =
  | { kind: 'revision'; revision: number }
  | { kind: 'library' | 'reference'; id: string };

export type PresetTestSource = { kind: 'draft' } | PresetComparisonSource;

/** The exact preset source used for one response, including its content identity. */
export interface PresetTestPresetUsed {
  source: PresetTestSource;
  label: string;
  revision?: number;
  version?: string;
}

/** Frozen when the request is sent, so later edits or deletion cannot rewrite its meaning. */
export interface PresetComparison {
  draft: { label: string; revision: number; preset: Preset };
  other: { label: string; source: PresetComparisonSource; preset: Preset };
  focus: string;
}

export interface PresetCocreatorModelSettings {
  /** This document's pick for the assistant or the tester. Null is unconfigured. */
  model: ModelRef | null;
  maxTokens: number;
  contextTokens?: number;
  temperature: number;
  reasoningEffort: 'auto' | 'min' | 'low' | 'medium' | 'high' | 'max';
}

export interface PresetCocreatorSettings {
  assistant: PresetCocreatorModelSettings;
  testing: PresetCocreatorModelSettings;
  assistantInstructions: string;
}

export interface ProposedPresetTest {
  id: string;
  message: string;
  restart: boolean;
  rationale: string;
  created: number;
  status: 'pending' | 'dismissed' | 'run';
}

export interface PresetTestScenario {
  /** The card's filename; null for a test with no character card (`character` is blank). */
  characterId: string | null;
  character: CardDataV2;
  greetingIndex: number;
  persona: Persona | null;
  worldInfoSources: WorldInfoSource[];
  worldInfoSettings: WorldInfoSettings;
  regexScripts: RegexScript[];
  /** Frozen variable state at the moment this scenario was created. */
  variables: {
    local: MacroVariableMap;
    global: MacroVariableMap;
  };
}

export interface PresetTestEvidence {
  id: string;
  created: number;
  messageId: string;
  swipeIndex: number;
  draftRevision: number;
  /** Absent on reports created before per-chat preset selection existed. */
  presetUsed?: PresetTestPresetUsed;
  connectionId: string;
  model: string;
  generationId: string;
  kind: 'send' | 'regenerate' | 'swipe';
  status: 'complete' | 'failed' | 'aborted';
  responseText: string;
  responseReasoning?: string;
  /** The selected response displaced by regenerate, retained as immutable evidence. */
  replacedResponse?: string;
  messages: ApiMessage[];
  body: ChatCompletionBody | null;
  tokenCounts: Record<string, number>;
  totalTokens: number;
  droppedMessages: number;
  macroWarnings: { macro: string; source: string }[];
  worldInfo?: unknown;
  finishReason?: string | null;
  promptTokens?: number;
  completionTokens?: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
  error?: string;
}

export interface PresetTest {
  id: string;
  title: string;
  created: number;
  modified: number;
  scenario: PresetTestScenario;
  presetSource: PresetTestSource;
  testingSettings: PresetCocreatorModelSettings;
  composerDraft: string;
  /** Private working copies. They never write back to application settings. */
  localVariables: MacroVariableMap;
  globalVariables: MacroVariableMap;
  messages: ChatMessage[];
  evidence: PresetTestEvidence[];
}

export interface PresetTestReport {
  id: string;
  created: number;
  testId: string;
  throughMessageId: string;
  note: string;
  testTitle?: string;
  characterName?: string;
  personaName?: string | null;
  /** The chosen visible response survives every report-section choice. */
  replyText?: string;
  presetUsed?: PresetTestPresetUsed;
  includeTranscript: boolean;
  includePrompt: boolean;
  includeDiagnostics: boolean;
  transcript?: ChatMessage[];
  evidence?: PresetTestEvidence;
}

export interface PresetTestBatchQueue {
  /** Full frozen reports; the section switches only trim copies when sending. */
  items: PresetTestReport[];
  note: string;
  includeTranscript: boolean;
  includePrompt: boolean;
  includeDiagnostics: boolean;
}

export interface PresetTestBatch {
  id: string;
  created: number;
  note: string;
  reports: PresetTestReport[];
}

/** Autosaved independently from the immutable preset revision history. */
export interface PresetCocreatorDocument {
  compaction?: CompactionState;
  settings: PresetCocreatorSettings;
  messages: PresetCocreatorMessage[];
  tests: PresetTest[];
  activeTestId: string | null;
  proposedTests: ProposedPresetTest[];
  batchQueue: PresetTestBatchQueue;
}

export interface PresetDraftRevision {
  revision: number;
  created: number;
  source: 'initial' | 'assistant' | 'manual' | 'restore';
  summary: string;
  turnId: string | null;
  operationId: string;
  preset: Preset;
  diff: PresetDiffEntry[];
  restoredFrom?: number;
}

export interface PresetCocreatorSessionSummary {
  id: string;
  title: string;
  created: number;
  modified: number;
  sourcePresetId: string | null;
  targetPresetId: string | null;
  draftRevision: number;
  testCount: number;
  lastMessage: string;
}

export interface PresetCocreatorSession extends PresetCocreatorSessionSummary {
  documentRevision: number;
  targetPresetVersion: string | null;
  document: PresetCocreatorDocument;
  current: PresetDraftRevision;
  history: PresetDraftRevision[];
}

export interface CreatePresetCocreatorSession {
  /** Null/absent starts from WackChatter's built-in default and has no publication target. */
  presetId?: string | null;
  title?: string;
  settings?: Partial<PresetCocreatorSettings>;
}

export interface SavePresetCocreatorDocument {
  expectedRevision: number;
  operationId: string;
  document: PresetCocreatorDocument;
}

export interface RenamePresetCocreatorSessionRequest {
  title: string;
}

export interface PatchPresetDraftRequest {
  expectedRevision: number;
  operationId: string;
  source: 'assistant' | 'manual';
  summary: string;
  turnId?: string | null;
  operations: JsonPatchOperation[];
}

export interface ReplacePresetDraftRequest {
  expectedRevision: number;
  operationId: string;
  summary: string;
  preset: Preset;
}

export interface RestorePresetDraftRequest {
  expectedRevision: number;
  operationId: string;
  revision: number;
  summary?: string;
}

export interface PublishPresetDraftRequest {
  revision: number;
  operationId: string;
  mode: 'update' | 'new' | 'overwrite';
  name?: string;
  expectedPresetVersion?: string | null;
}

export interface PublishPresetDraftResult {
  presetId: string;
  version: string;
  revision: number;
  created: boolean;
}

/**
 * A read-only example preset from `data/reference-presets` — SillyTavern-format JSONs kept
 * out of the live preset list so the Co-Creator assistant can study them without cluttering
 * the user's own presets. The filename is the identity, same as a library preset.
 */
export interface ReferencePresetSummary {
  id: string;
  name: string;
  modified: number;
}

export interface ReferencePresetRecord extends ReferencePresetSummary {
  /** sha256 of the raw file — the read-side analogue of a preset's content version. */
  version: string;
  /** The file normalised for the app/assistant. */
  preset: Preset;
  /** The file exactly as stored — reference files are kept verbatim. */
  raw: string;
}
