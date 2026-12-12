import { memoryDocuments, transcriptDocuments } from '@shared/nexus/retrieve.ts';
import { pendingMessages } from '@shared/nexus/state.ts';
import type { NexusDocument, NexusState } from '@shared/nexus/types.ts';
import type { ChatMessage } from '@shared/types/chat.ts';

/**
 * Nexus's standing work on a transcript — its search documents (every message cut into
 * passages and fingerprinted) and its count of messages awaiting collection (every message
 * fingerprinted again) — is a full pass over the chat's text, redone whenever the transcript
 * changes: tens of milliseconds on a long chat. A chat whose memory is the classic summary,
 * or none, pays nothing for it.
 */
const NO_DOCUMENTS: readonly NexusDocument[] = [];

/** The documents the local index embeds. Only a Nexus chat indexes, so only it builds them. */
export function indexDocuments(
  enabled: boolean,
  nexus: NexusState,
  messages: readonly ChatMessage[],
): readonly NexusDocument[] {
  return enabled
    ? [...memoryDocuments(nexus, messages), ...transcriptDocuments(messages)]
    : NO_DOCUMENTS;
}

/**
 * Messages awaiting collection, while something can read the count: a Nexus chat (its
 * memory tool, automatic collection) or the explorer, which also opens on a chat that uses
 * another memory and reports what is waiting there. Otherwise nothing reads it: zero.
 */
export function pendingCount(
  shown: boolean,
  nexus: NexusState,
  messages: readonly ChatMessage[],
): number {
  return shown ? pendingMessages(nexus, messages).length : 0;
}
