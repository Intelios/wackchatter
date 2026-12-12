import { Database } from 'bun:sqlite';
import { describe, expect, test } from 'bun:test';
import { type CocreatorStore, createCocreatorStore } from '@server/lib/cocreator.ts';
import { createSchema } from '@server/lib/db.ts';
import { toChatMessage, userMessage } from '@shared/chat/message.ts';
import { emptyStash } from '@shared/cocreator/stash.ts';
import type { CocreatorSaveBody, CocreatorSaveSnapshot } from '@shared/types/cocreator.ts';
import { DEFAULT_EXAMPLE_FIELDS } from '@shared/types/cocreator.ts';
import { ApiError } from '../../lib/api.ts';
import { CocreatorSaveQueue, type CocreatorSaveTransport } from './cocreatorPersistence.ts';

test('one session queue retains immutable side context and drains a newer main/side save arriving mid-write', async () => {
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  const writes: CocreatorSaveBody[] = [];
  const queue = new CocreatorSaveQueue(async (snapshot) => {
    writes.push(snapshot);
    if (snapshot.revision === 1) await pending;
  }, 60000);
  const first: CocreatorSaveSnapshot = {
    sessionId: 'session',
    revision: 1,
    saveId: 'save-1',
    title: 'Test',
    stash: emptyStash(),
    examples: { cards: [], fields: { ...DEFAULT_EXAMPLE_FIELDS } },
    settings: {},
    finishedAvatar: null,
    messages: [],
    sideChat: {
      snapshot: {
        capturedAt: 1,
        systemPrompt: 'Frozen.',
        exampleBlock: '',
        messages: [{ role: 'user', content: 'Original background.' }],
      },
      settings: {},
      messages: [],
    },
  };
  queue.adopt('session', 0);
  queue.schedule(first);
  const flushing = queue.flush('session');
  first.sideChat!.snapshot.messages[0]!.content = 'Mutated later.';
  queue.schedule({ ...first, revision: 2, saveId: 'save-2', title: 'New main edit' });
  release();
  await flushing;
  expect(writes.map((w) => w.revision)).toEqual([1, 2]);
  expect(writes[0]?.sideChat?.snapshot.messages[0]?.content).toBe('Original background.');
  expect(writes[1]?.title).toBe('New main edit');
});

/*
 * The queue wired to the real session store, so the revision race is the server's own.
 * One queue is one tab.
 */
describe('CocreatorSaveQueue against the session store', () => {
  function storeTransport(store: CocreatorStore): CocreatorSaveTransport {
    return async (body) => {
      // The wire: the store sees parsed JSON, never the queue's own objects.
      const input = JSON.parse(JSON.stringify(body));
      const result = store.replaceSession(body.sessionId, input);
      if (result.kind === 'saved') return result.session;
      if (result.kind === 'notFound') throw new ApiError('Session not found.', 404, null);
      throw new ApiError('Session changed elsewhere.', 409, {
        error: 'Session changed elsewhere.',
        ...result.conflict,
      });
    };
  }

  function openStore() {
    const database = new Database(':memory:');
    database.exec('PRAGMA foreign_keys = ON');
    createSchema(database);
    const store = createCocreatorStore(database);
    const session = store.createSession({ title: 'Two tabs' });
    const snapshot = (revision: number, saveId: string, ids: string[]): CocreatorSaveSnapshot => ({
      sessionId: session.id,
      revision,
      saveId,
      title: session.title,
      stash: session.stash,
      examples: session.examples,
      settings: session.settings,
      finishedAvatar: null,
      messages: ids.map((id) => toChatMessage(userMessage(id, 'User', id, null))),
      sideChat: null,
    });
    const ids = () => store.getSession(session.id)!.messages.map((message) => message.id);
    return { store, session, snapshot, ids };
  }

  test('a second tab cannot overwrite the first by having made more edits', async () => {
    const { store, session, snapshot, ids } = openStore();
    const tabA = new CocreatorSaveQueue(storeTransport(store), 60_000);
    const tabB = new CocreatorSaveQueue(storeTransport(store), 60_000);
    tabA.adopt(session.id, session.revision);
    tabB.adopt(session.id, session.revision);

    tabA.schedule(snapshot(1, 'a-1', ['from-a']));
    await tabA.flush(session.id);

    // Two edits in the other tab: its document is a revision past the server's.
    tabB.schedule(snapshot(1, 'b-1', ['from-b-1']));
    tabB.schedule(snapshot(2, 'b-2', ['from-b-1', 'from-b-2']));
    await expect(tabB.flush(session.id)).rejects.toThrow('Session changed elsewhere.');

    // The first tab's message survives, and the second tab still holds its own edits.
    expect(ids()).toEqual(['from-a']);
    expect(store.getSession(session.id)!.revision).toBe(1);
    expect(tabB.holds(session.id)).toBe(true);
  });

  test('a save that landed without its answer is recovered by the next one', async () => {
    const { store, session, snapshot, ids } = openStore();
    const transport = storeTransport(store);
    let loseAnswer = true;
    const tab = new CocreatorSaveQueue(async (body, options) => {
      const saved = await transport(body, options);
      if (loseAnswer) {
        loseAnswer = false;
        throw new Error('network dropped the response');
      }
      return saved;
    }, 60_000);
    tab.adopt(session.id, session.revision);

    tab.schedule(snapshot(1, 'tab-1', ['a']));
    await expect(tab.flush(session.id)).rejects.toThrow('network dropped the response');
    expect(ids()).toEqual(['a']);

    // The server holds this tab's own revision 1, so the next save builds on it.
    tab.schedule(snapshot(2, 'tab-2', ['a', 'b']));
    await tab.flush(session.id);

    expect(ids()).toEqual(['a', 'b']);
    expect(store.getSession(session.id)!.revision).toBe(2);
  });

  test('a redelivery of the save that landed is acknowledged, not a conflict', async () => {
    const { store, session, snapshot, ids } = openStore();
    const tab = new CocreatorSaveQueue(storeTransport(store), 60_000);
    tab.adopt(session.id, session.revision);

    tab.schedule(snapshot(1, 'tab-1', ['a']));
    // Pagehide's keepalive and the debounced flush can both carry the same record.
    tab.flushForPagehide();
    await tab.flush(session.id);

    expect(ids()).toEqual(['a']);
    expect(store.getSession(session.id)!.revision).toBe(1);
  });
});
