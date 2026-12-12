import { Database } from 'bun:sqlite';
import { describe, expect, test } from 'bun:test';
import { type ChatSaveInput, type ChatStore, createChatStore } from '@server/lib/chats.ts';
import { createSchema } from '@server/lib/db.ts';
import { type MessageState, userMessage } from '@shared/chat/message.ts';
import type { ChatSaveBody, ChatSaveRecord } from '@shared/chat/save.ts';
import { ApiError } from '../../lib/api.ts';
import { ChatSaveQueue, type ChatSaveTransport } from './chatPersistence.ts';

function state(id: string, text = 'hi'): MessageState {
  return userMessage(id, 'User', text, null);
}

function record(
  chatId: string,
  revision: number,
  states: MessageState[],
  overrides: Partial<ChatSaveRecord> = {},
): ChatSaveRecord {
  return {
    chatId,
    revision,
    saveId: `save-${chatId}-${revision}`,
    title: `${chatId} title`,
    metadata: { persona: 'p1' },
    states,
    ...overrides,
  };
}

/** A 409 as the route sends it: the server's revision and the save that wrote it. */
function staleError(currentRevision: number, currentSaveId: string | null = null): ApiError {
  return new ApiError('Chat changed elsewhere.', 409, {
    code: 'stale_revision',
    currentRevision,
    currentSaveId,
  });
}

describe('ChatSaveQueue', () => {
  test('after adopt, a save ships only the changed messages', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);

    const a = state('a');
    const b = state('b');
    const c = state('c');
    const metadata = { persona: 'p1' };
    queue.adopt('chat', 2, { title: 'chat title', metadata, states: [a, b] });
    queue.schedule(record('chat', 3, [a, { ...b, swipes: ['edited'] }, c], { metadata }));

    await queue.flush('chat');

    expect(bodies).toHaveLength(1);
    expect(bodies[0]).toMatchObject({ revision: 3, baseRevision: 2 });
    expect(bodies[0]!.order).toEqual(['a', 'b', 'c']);
    expect(bodies[0]!.upsert?.map((m) => m.id).sort()).toEqual(['b', 'c']);
    // Unchanged head fields are not shipped either.
    expect(bodies[0]!.title).toBeUndefined();
    expect(bodies[0]!.metadata).toBeUndefined();
  });

  test('a metadata-only change sends no transcript fields', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);

    const a = state('a');
    queue.adopt('chat', 1, { title: 'chat title', metadata: { persona: 'p1' }, states: [a] });
    queue.schedule(record('chat', 2, [a], { metadata: { persona: 'other' } }));

    await queue.flush('chat');

    expect(bodies[0]).toMatchObject({ revision: 2, metadata: { persona: 'other' } });
    expect(bodies[0]!.order).toBeUndefined();
    expect(bodies[0]!.upsert).toBeUndefined();
  });

  test('serializes revisions and diffs each against the last acknowledged save', async () => {
    const bodies: ChatSaveBody[] = [];
    let releaseFirst!: () => void;
    const firstSave = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
      if (body.revision === 1) await firstSave;
    }, 60_000);
    const metadata = { persona: 'p1' };
    queue.adopt('chat', 0, { title: 'chat title', metadata, states: [] });

    const a = state('a');
    const b = state('b');
    queue.schedule(record('chat', 1, [a], { metadata }));
    const flushing = queue.flush('chat');
    await Promise.resolve();
    queue.schedule(record('chat', 2, [a, b], { metadata }));
    releaseFirst();
    await flushing;

    expect(bodies.map((body) => body.revision)).toEqual([1, 2]);
    // The second save is a delta on the first, not a resend.
    expect(bodies[1]).toMatchObject({ baseRevision: 1, order: ['a', 'b'] });
    expect(bodies[1]!.upsert?.map((m) => m.id)).toEqual(['b']);
  });

  test('a stale delta on its own lost save retries once as the whole document', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
      // Revision 3 landed, but its answer never arrived.
      if (bodies.length === 1) throw new Error('offline');
      // So revision 4, computed against 2, finds the server holding our own 3.
      if (bodies.length === 2) throw staleError(3, 'save-chat-3');
    }, 60_000);
    const metadata = { persona: 'p1' };
    const a = state('a');
    const b = state('b');
    queue.adopt('chat', 2, { title: 'chat title', metadata, states: [a] });
    queue.schedule(record('chat', 3, [a, b], { metadata }));
    await expect(queue.flush('chat')).rejects.toThrow('offline');
    queue.schedule(record('chat', 4, [a, b, state('c')], { metadata }));

    await queue.flush('chat');

    expect(bodies).toHaveLength(3);
    expect(bodies[1]).toMatchObject({ revision: 4, baseRevision: 2 });
    expect(bodies[2]).toMatchObject({
      revision: 4,
      baseRevision: 3,
      title: 'chat title',
      metadata,
      order: ['a', 'b', 'c'],
    });
    expect(bodies[2]!.upsert).toHaveLength(3);
  });

  test('a stale answer naming another writer’s save is a conflict, not retried', async () => {
    // Another tab saved revision 1; this one, two edits on, holds revision 2.
    for (const writer of ['other-tab-1', null]) {
      let attempts = 0;
      const queue = new ChatSaveQueue(async () => {
        attempts++;
        throw staleError(1, writer);
      }, 60_000);
      queue.adopt('chat', 0, { title: 'chat title', metadata: {}, states: [] });
      queue.schedule(record('chat', 2, [state('a'), state('b')]));

      await expect(queue.flush('chat')).rejects.toThrow('Chat changed elsewhere.');
      expect(attempts).toBe(1);
      // Both versions survive: the server keeps its own, the queue keeps this one.
      expect(queue.holds('chat')).toBe(true);
    }
  });

  test('a failed save keeps its record and its idempotency token for the retry', async () => {
    const bodies: ChatSaveBody[] = [];
    let attempts = 0;
    const failures: string[] = [];
    const queue = new ChatSaveQueue(
      async (_chatId, body) => {
        attempts++;
        bodies.push(body);
        if (attempts === 1) throw new Error('offline');
      },
      60_000,
      { onFailed: (_chatId, error) => failures.push(error.message) },
    );
    queue.adopt('chat', 0, { title: 'chat title', metadata: {}, states: [] });
    queue.schedule(record('chat', 1, [state('a')]));

    await expect(queue.flush('chat')).rejects.toThrow('offline');
    await queue.retry('chat');

    expect(attempts).toBe(2);
    expect(failures).toEqual(['offline']);
    // Same save unit, same token — the retry is replay-safe by construction.
    expect(bodies.map((body) => body.saveId)).toEqual(['save-chat-1', 'save-chat-1']);
  });

  test('a keepalive redelivery carries the same token the flush does', async () => {
    const sends: { body: ChatSaveBody; options?: Pick<RequestInit, 'keepalive'> }[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body, options) => {
      sends.push({ body, options });
    }, 60_000);
    queue.adopt('chat', 0, { title: 'chat title', metadata: {}, states: [] });
    queue.schedule(record('chat', 1, [state('a')]));

    queue.flushForPagehide();
    await Promise.resolve();
    await queue.flush('chat');

    // Pagehide is best-effort, then the debounced flush may send the same record again:
    // only the shared token keeps that redelivery from conflicting with itself.
    expect(sends.map(({ body }) => body.saveId)).toEqual(['save-chat-1', 'save-chat-1']);
    expect(sends[0]!.options).toEqual({ keepalive: true });
  });

  test('a late adopt offer while dirty is ignored', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);
    const a = state('a');
    queue.schedule(record('chat', 1, [a]));
    // Dirt already queued: a load landing now cannot be the document the queued save
    // was computed against.
    queue.adopt('chat', 0, { title: 'chat title', metadata: {}, states: [state('old')] });

    await queue.flush('chat');

    // No trusted base, so the whole document goes — the adopt was not applied.
    expect(bodies).toHaveLength(1);
    expect(bodies[0]!.order).toEqual(['a']);
    expect(bodies[0]!.upsert).toHaveLength(1);
    expect(bodies[0]!.metadata).toBeDefined();
  });

  test('a save scheduled before any adopt is the whole document', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);
    queue.adopt('chat', 0);
    queue.schedule(record('chat', 1, [state('a')]));

    await queue.flush('chat');

    expect(bodies[0]).toMatchObject({ baseRevision: 0, order: ['a'] });
    expect(bodies[0]!.upsert).toHaveLength(1);
    expect(bodies[0]!.title).toBe('chat title');
    expect(bodies[0]!.metadata).toBeDefined();
  });
  test('browsing many chats retains no transcripts once they are released', async () => {
    const queue = new ChatSaveQueue(async () => {}, 60_000);
    const messages = Array.from({ length: 1000 }, (_, i) => state(`m${i}`));
    for (let i = 0; i < 100; i++) {
      const chatId = `chat-${i}`;
      queue.adopt(chatId, 1, { title: 'title', metadata: {}, states: messages });
      queue.schedule(record(chatId, 2, [...messages, state(`new-${i}`)]));
      await queue.flush(chatId);
      queue.release(chatId);
    }
    expect(Array.from({ length: 100 }, (_, i) => queue.holds(`chat-${i}`))).not.toContain(true);
  });

  test('a released chat still has unsaved changes saved, then lets them go', async () => {
    const bodies: ChatSaveBody[] = [];
    let fail = true;
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      if (fail) throw new Error('offline');
      bodies.push(body);
    }, 60_000);
    queue.adopt('chat', 1, { title: 'chat title', metadata: {}, states: [state('a')] });
    queue.schedule(record('chat', 2, [state('a'), state('b')]));
    await expect(queue.flush('chat')).rejects.toThrow('offline');

    queue.release('chat');
    // Dirty: the record and its base stay until a save lands.
    expect(queue.holds('chat')).toBe(true);

    fail = false;
    await queue.retry('chat');
    expect(bodies).toHaveLength(1);
    expect(bodies[0]).toMatchObject({ revision: 2, baseRevision: 1 });
    expect(queue.holds('chat')).toBe(false);
  });

  test('a release during an in-flight save waits for it to settle', async () => {
    let finish: () => void = () => {};
    const queue = new ChatSaveQueue(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
      60_000,
    );
    queue.adopt('chat', 1, { title: 'chat title', metadata: {}, states: [] });
    queue.schedule(record('chat', 2, [state('a')]));
    const flushing = queue.flush('chat');
    queue.release('chat');
    expect(queue.holds('chat')).toBe(true);

    finish();
    await flushing;
    expect(queue.holds('chat')).toBe(false);
  });

  test('reopening a released chat keeps its revision and diffs against the new load', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);
    const a = state('a');
    queue.adopt('chat', 1, { title: 'chat title', metadata: {}, states: [] });
    queue.schedule(record('chat', 2, [a]));
    await queue.flush('chat');
    queue.release('chat');

    // A stale record for the released chat is still refused by revision.
    queue.schedule(record('chat', 2, [state('stale')]));
    await queue.flush('chat');
    expect(bodies).toHaveLength(1);

    queue.adopt('chat', 2, { title: 'chat title', metadata: {}, states: [a] });
    queue.schedule(record('chat', 3, [a, state('b')]));
    await queue.flush('chat');

    expect(bodies).toHaveLength(2);
    expect(bodies[1]).toMatchObject({ revision: 3, baseRevision: 2 });
    expect(bodies[1]!.upsert?.map((m) => m.id)).toEqual(['b']);
  });

  test('a released chat saved without a reload sends the whole document at its acked revision', async () => {
    const bodies: ChatSaveBody[] = [];
    const queue = new ChatSaveQueue(async (_chatId, body) => {
      bodies.push(body);
    }, 60_000);
    queue.adopt('chat', 1, { title: 'chat title', metadata: {}, states: [] });
    queue.schedule(record('chat', 2, [state('a')]));
    await queue.flush('chat');
    queue.release('chat');

    // A background writer (the summary, say) saving the chat after it was left.
    queue.schedule(record('chat', 3, [state('a'), state('b')]));
    await queue.flush('chat');

    expect(bodies[1]).toMatchObject({ revision: 3, baseRevision: 2, order: ['a', 'b'] });
    expect(bodies[1]!.upsert).toHaveLength(2);
    expect(queue.holds('chat')).toBe(false);
  });
});

/*
 * The queue wired to the real chat store, so the compare-and-swap and the save token are
 * the server's own. One queue is one tab.
 */
describe('ChatSaveQueue against the chat store', () => {
  function storeTransport(store: ChatStore): ChatSaveTransport {
    return async (chatId, body) => {
      // The wire: the store sees parsed JSON, never the queue's own objects.
      const result = store.saveChat(chatId, JSON.parse(JSON.stringify(body)) as ChatSaveInput);
      if (result.kind === 'saved') return result.ack;
      if (result.kind === 'notFound') throw new ApiError('Chat not found.', 404, null);
      throw new ApiError('Chat changed elsewhere.', 409, {
        error: 'Chat changed elsewhere.',
        ...result.conflict,
      });
    };
  }

  function openStore() {
    const database = new Database(':memory:');
    database.exec('PRAGMA foreign_keys = ON');
    createSchema(database);
    const store = createChatStore(database, { backupDir: null });
    const chat = store.createChat({ characterId: 'Seraphina.png', title: 'Two tabs' });
    const base = { title: chat.title, metadata: chat.metadata, states: [] };
    const ids = () => store.getChat(chat.id)!.messages.map((message) => message.id);
    return { store, chat, base, ids };
  }

  test('a second tab cannot overwrite the first by having made more edits', async () => {
    const { store, chat, base, ids } = openStore();
    const tabA = new ChatSaveQueue(storeTransport(store), 60_000);
    const tabB = new ChatSaveQueue(storeTransport(store), 60_000);
    tabA.adopt(chat.id, chat.revision, base);
    tabB.adopt(chat.id, chat.revision, base);
    const head = { title: base.title, metadata: base.metadata };

    tabA.schedule(record(chat.id, 1, [state('from-a')], { ...head, saveId: 'a-1' }));
    await tabA.flush(chat.id);

    // Two edits in the other tab: its record is a revision past the server's.
    const b1 = state('from-b-1');
    tabB.schedule(record(chat.id, 1, [b1], { ...head, saveId: 'b-1' }));
    tabB.schedule(record(chat.id, 2, [b1, state('from-b-2')], { ...head, saveId: 'b-2' }));
    await expect(tabB.flush(chat.id)).rejects.toThrow('Chat changed elsewhere.');

    // The first tab's message survives, and the second tab still holds its own edits.
    expect(ids()).toEqual(['from-a']);
    expect(store.getChat(chat.id)!.revision).toBe(1);
    expect(tabB.holds(chat.id)).toBe(true);
  });

  test('a save that landed without its answer is recovered by the next one', async () => {
    const { store, chat, base, ids } = openStore();
    const transport = storeTransport(store);
    let loseAnswer = true;
    const tab = new ChatSaveQueue(async (chatId, body, options) => {
      const ack = await transport(chatId, body, options);
      if (loseAnswer) {
        loseAnswer = false;
        throw new Error('network dropped the response');
      }
      return ack;
    }, 60_000);
    tab.adopt(chat.id, chat.revision, base);
    const head = { title: base.title, metadata: base.metadata };

    const a = state('a');
    tab.schedule(record(chat.id, 1, [a], { ...head, saveId: 'tab-1' }));
    await expect(tab.flush(chat.id)).rejects.toThrow('network dropped the response');
    expect(ids()).toEqual(['a']);

    // The server holds this tab's own revision 1; the delta claims base 0, so the queue
    // retries the whole document on top of it.
    tab.schedule(record(chat.id, 2, [a, state('b')], { ...head, saveId: 'tab-2' }));
    await tab.flush(chat.id);

    expect(ids()).toEqual(['a', 'b']);
    expect(store.getChat(chat.id)!.revision).toBe(2);
  });
});
