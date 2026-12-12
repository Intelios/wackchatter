import { describe, expect, test } from 'bun:test';
import { memoryDocuments, transcriptDocuments } from '@shared/nexus/retrieve.ts';
import { emptyNexus, messageFingerprint, pendingMessages } from '@shared/nexus/state.ts';
import type { ChatMessage } from '@shared/types/chat.ts';
import { indexDocuments, pendingCount } from './workload.ts';

const message = (id: string, mes: string): ChatMessage => ({
  id,
  mes,
  name: 'Joe',
  is_user: false,
  is_system: false,
  send_date: '',
});
const messages = [
  message('a', 'I live in London.'),
  message('b', 'I moved to Paris.'),
  message('c', 'x'.repeat(2000)),
];
const nexus = { ...emptyNexus(), processed: { a: messageFingerprint(messages[0]!) } };

/** A transcript that fails the test if anything reads a message's text. */
function untouchable(): ChatMessage[] {
  return messages.map((m) => {
    const copy = { ...m };
    Object.defineProperty(copy, 'mes', {
      get() {
        throw new Error('read the transcript');
      },
    });
    return copy;
  });
}

describe('Nexus work on a chat whose memory is not Nexus', () => {
  test('builds no index documents and reads no text', () => {
    expect(indexDocuments(false, nexus, untouchable())).toEqual([]);
  });

  test('counts nothing pending and reads no text while no panel shows the count', () => {
    expect(pendingCount(false, nexus, untouchable())).toBe(0);
  });

  test('returns one shared empty list, so the index effect sees no change', () => {
    expect(indexDocuments(false, nexus, messages)).toBe(indexDocuments(false, emptyNexus(), []));
  });
});

describe('Nexus work on a Nexus chat', () => {
  test('indexes memories and every transcript passage', () => {
    const docs = indexDocuments(true, nexus, messages);
    expect(docs).toEqual([...memoryDocuments(nexus, messages), ...transcriptDocuments(messages)]);
    expect(docs.length).toBeGreaterThan(messages.length);
  });

  test('counts the messages awaiting collection', () => {
    expect(pendingCount(true, nexus, messages)).toBe(pendingMessages(nexus, messages).length);
    expect(pendingCount(true, nexus, messages)).toBe(2);
  });
});
