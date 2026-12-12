import { Database } from 'bun:sqlite';
import { beforeEach, describe, expect, test } from 'bun:test';
import { blankCardData } from '../../shared/card/blank.ts';
import { emptyStash, setSlot } from '../../shared/cocreator/stash.ts';
import type { ChatMessage } from '../../shared/types/chat.ts';
import type { CardStash, CocreatorSession, StashProvenance } from '../../shared/types/cocreator.ts';
import {
  type CocreatorSaveResult,
  type CocreatorStore,
  createCocreatorStore,
  normalizeExamples,
  normalizeSessionSettings,
} from './cocreator.ts';
import { createSchema } from './db.ts';

let store: CocreatorStore;
let database: Database;

beforeEach(() => {
  database = new Database(':memory:');
  // Mirrors openDatabase. foreign_keys is per-connection, so a test that forgets it would
  // silently pass the cascade check below against a database that never cascades.
  database.exec('PRAGMA foreign_keys = ON');
  createSchema(database);
  store = createCocreatorStore(database);
});

const provenance: StashProvenance = {
  messageId: 'm1',
  swipeIndex: 0,
  at: '2026-08-13T10:00:00.000Z',
  source: 'block',
};

test('new compaction defaults and explicit session state round-trip without changing messages', () => {
  const session = store.createSession({});
  expect(session.compaction?.automatic).toBe(true);
  const compaction = { automatic: false, history: [] };
  const saved = store.replaceSession(session.id, {
    revision: 1,
    messages: session.messages,
    compaction,
  });
  expect(saved.kind).toBe('saved');
  expect(store.getSession(session.id)?.compaction).toEqual(compaction);
  expect(store.getSession(session.id)?.messages).toEqual(session.messages);
  store.patchSession(session.id, { revision: 2, title: 'Renamed' });
  expect(store.getSession(session.id)?.compaction).toEqual(compaction);
});

describe('complete working cards', () => {
  const baseline = () => ({
    card: {
      spec: 'chara_card_v3' as const,
      unknown: 7,
      data: { ...blankCardData('Alice'), extensions: { world: 'Town' } },
    },
    portraitVersion: 'original-art',
  });
  test('creation commits the baseline, inherited portrait and every seeded field together', () => {
    const stash = setSlot(emptyStash(), 'description', '  Exact\n', provenance);
    const session = store.createSession({
      seedAvatar: 'Alice.png',
      stash,
      baseline: baseline(),
      avatar: 'inherited.png',
    });
    expect(session.stash.description?.text).toBe('  Exact\n');
    expect(session.baseline).toEqual(baseline());
    expect(session.targetAvatar).toBe('Alice.png');
    expect(session.avatar).toBe('inherited.png');
    expect(session.portraitChanged).toBe(false);
    expect(session.messages).toEqual([]);
  });
  test('a saved copy becomes the target; repeated snapshots cannot resurrect renamed targets', () => {
    const created = store.createSession({ seedAvatar: 'Alice.png', baseline: baseline() });
    const publication = { id: 'save-once', avatar: 'Copy.png' };
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        messages: [],
        baseline: baseline(),
        publication,
        finishedAvatar: 'Copy.png',
      }),
    );
    store.reassignSeedCard('Copy.png', 'Renamed.png');
    const result = saved(
      store.replaceSession(created.id, {
        revision: 2,
        messages: [],
        publication,
        finishedAvatar: 'Copy.png',
      }),
    );
    expect(result.seedAvatar).toBe('Alice.png');
    expect(result.targetAvatar).toBe('Renamed.png');
    expect(result.finishedAvatar).toBe('Renamed.png');
    store.reassignSeedCard('Renamed.png', null);
    expect(store.getSession(created.id)?.targetAvatar).toBeNull();
    expect(store.getSession(created.id)?.baseline).toEqual(baseline());
  });
  test('portrait writes preserve the side scratchpad and mark only the artwork dirty', () => {
    const created = store.createSession({ seedAvatar: 'Alice.png', baseline: baseline() });
    saved(store.replaceSession(created.id, { revision: 1, messages: [], sideChat: sideChat() }));
    const art = store.setSessionAvatar(created.id, 'changed.png')!;
    expect(art.sideChat?.snapshot.systemPrompt).toBe('Design a lighthouse keeper.');
    expect(art.baseline).toEqual(baseline());
    expect(art.portraitChanged).toBe(true);
    expect(art.revision).toBe(1);
    saved(
      store.replaceSession(created.id, {
        revision: 2,
        messages: [],
        publication: { id: 'p', avatar: 'Alice.png' },
        baseline: baseline(),
      }),
    );
    expect(store.getSession(created.id)?.portraitChanged).toBe(false);
  });
});

function message(overrides: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: crypto.randomUUID(),
    name: 'message',
    is_user: false,
    is_system: false,
    mes: 'Hello.',
    send_date: '2026-01-01T00:00:00.000Z',
    ...overrides,
  };
}

function saved(result: CocreatorSaveResult): CocreatorSession {
  expect(result.kind).toBe('saved');
  if (result.kind !== 'saved') throw new Error('Expected the save to succeed.');
  return result.session;
}

function filledStash(): CardStash {
  let stash = setSlot(emptyStash(), 'description', 'Tall and tired.', provenance);
  stash = setSlot(stash, 'alternate_greeting', 'The lanterns are lit.', provenance);
  stash = setSlot(stash, 'tags', 'gothic, keeper', provenance);
  return stash;
}

const sideChat = () => ({
  snapshot: {
    capturedAt: 123,
    systemPrompt: 'Design a lighthouse keeper.',
    exampleBlock: 'An example frozen in time.',
    messages: [{ role: 'assistant' as const, content: 'What is her name?' }],
  },
  settings: { model: { connectionId: 'side', modelId: 'cheap' }, outputTokens: 2048 },
  messages: [message({ id: 'side-answer', mes: 'Elowen.', extra: { model: 'side-model' } })],
});

describe('side scratchpad persistence', () => {
  test('existing and new sessions have no scratchpad until one is opened', () => {
    expect(store.createSession({}).sideChat).toBeNull();
  });

  test('snapshot, settings and repaired side swipes round-trip without entering the main transcript', () => {
    const created = store.createSession({});
    const side = sideChat();
    side.messages[0]!.swipes = ['Stale text.', 'Another name.'];
    side.messages[0]!.swipe_id = 0;
    const result = saved(
      store.replaceSession(created.id, {
        revision: 1,
        messages: [message({ id: 'main', mes: 'Main only.' })],
        sideChat: side,
        stash: setSlot(emptyStash(), 'name', 'Elowen.', { ...provenance, conversation: 'side' }),
      }),
    );
    expect(result.sideChat?.snapshot).toEqual(side.snapshot);
    expect(result.sideChat?.settings).toEqual(side.settings);
    expect(result.stash.name?.provenance.conversation).toBe('side');
    expect(result.sideChat?.messages[0]?.swipes).toEqual(['Elowen.', 'Another name.']);
    expect(result.sideChat?.messages[0]?.swipe_info).toHaveLength(2);
    expect(result.messages.map((m) => m.mes)).toEqual(['Main only.']);
    expect(store.listSessions()[0]?.messageCount).toBe(1);
    const raw = database
      .query<{ side_chat: string }, [string]>(
        'SELECT side_chat FROM cocreator_sessions WHERE id = ?',
      )
      .get(created.id)!;
    expect(JSON.parse(raw.side_chat).messages[0]).not.toHaveProperty('mes');
  });

  test('omitted scratchpad survives main saves and metadata patches; null explicitly clears it', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, messages: [], sideChat: sideChat() }));
    saved(store.replaceSession(created.id, { revision: 2, messages: [message()] }));
    saved(store.patchSession(created.id, { revision: 3, title: 'Renamed' }));
    expect(store.getSession(created.id)?.sideChat?.messages[0]?.mes).toBe('Elowen.');
    saved(store.replaceSession(created.id, { revision: 4, messages: [], sideChat: null }));
    expect(store.getSession(created.id)?.sideChat).toBeNull();
  });

  test('same-revision retries are idempotent and conflicting side changes are rejected', () => {
    const created = store.createSession({});
    const input = { revision: 1, messages: [], sideChat: sideChat() };
    const first = saved(store.replaceSession(created.id, input));
    expect(store.replaceSession(created.id, { ...input, sideChat: first.sideChat }).kind).toBe(
      'saved',
    );
    expect(store.replaceSession(created.id, { ...input, sideChat: null }).kind).toBe('stale');
    expect(store.replaceSession(created.id, { ...input, revision: 0 }).kind).toBe('stale');
    expect(store.deleteSession(created.id)).toBe(true);
    expect(store.getSession(created.id)).toBeNull();
  });
});

describe('creating and reading', () => {
  test('a new session starts empty at revision 0', () => {
    const session = store.createSession({});

    expect(session.revision).toBe(0);
    expect(session.title).toBe('Untitled session');
    expect(session.messages).toEqual([]);
    expect(session.stash).toEqual(emptyStash());
    expect(session.examples.cards).toEqual([]);
    expect(session.settings).toEqual({});
    expect(session.avatar).toBeNull();
    expect(session.finishedAvatar).toBeNull();
    expect(session.seedAvatar).toBeNull();
  });

  test('a seeded session records its seed at creation', () => {
    const session = store.createSession({ title: 'Seraphina', seedAvatar: 'Seraphina.png' });

    expect(session.title).toBe('Seraphina');
    expect(session.seedAvatar).toBe('Seraphina.png');
  });

  test('whole-session and metadata saves preserve the seed — it is write-once', () => {
    const created = store.createSession({ seedAvatar: 'Seraphina.png' });
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        stash: filledStash(),
        messages: [message({ mes: 'Hi.' })],
      }),
    );
    saved(store.patchSession(created.id, { revision: 2, title: 'Renamed by the desk' }));

    expect(store.getSession(created.id)!.seedAvatar).toBe('Seraphina.png');
  });

  test('stash, examples and settings round-trip through their JSON columns', () => {
    const created = store.createSession({ title: 'Gothic lighthouse keeper' });
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        stash: filledStash(),
        examples: {
          cards: ['Seraphina.png'],
          fields: { ...created.examples.fields, mes_example: true },
        },
        settings: {
          model: { connectionId: 'c1', modelId: 'design-model' },
          presetId: null,
          systemPrompt: 'Custom.',
          analysisPrompt: 'Inspect these.',
          outputTokens: 16384,
          contextTokens: 65536,
        },
        messages: [message({ mes: 'Hi.' })],
      }),
    );

    const read = store.getSession(created.id)!;
    expect(read.title).toBe('Gothic lighthouse keeper');
    expect(read.stash.description?.text).toBe('Tall and tired.');
    expect(read.stash.alternate_greetings).toHaveLength(1);
    expect(read.stash.tags.map((entry) => entry.text)).toEqual(['gothic', 'keeper']);
    expect(read.examples.cards).toEqual(['Seraphina.png']);
    expect(read.examples.fields.mes_example).toBe(true);
    expect(read.settings).toEqual({
      model: { connectionId: 'c1', modelId: 'design-model' },
      presetId: null,
      systemPrompt: 'Custom.',
      analysisPrompt: 'Inspect these.',
      outputTokens: 16384,
      contextTokens: 65536,
    });
    expect(read.messages.map((entry) => entry.mes)).toEqual(['Hi.']);
  });

  test('an unknown id reads as null rather than throwing', () => {
    expect(store.getSession('nope')).toBeNull();
  });
});

describe('the revision race', () => {
  test('a save below the stored revision is stale and reports the current one', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 3, messages: [message()] }));

    const result = store.replaceSession(created.id, { revision: 2, messages: [] });
    expect(result).toEqual({
      kind: 'stale',
      conflict: { code: 'stale_revision', currentRevision: 3, currentSaveId: null },
    });
  });

  test('a save made from an older revision is stale however far ahead it counts', () => {
    const created = store.createSession({});
    // Another tab saved revision 1.
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        baseRevision: 0,
        saveId: 'tab-a-1',
        messages: [message({ id: 'from-a', mes: 'A.' })],
      }),
    );

    // This tab loaded revision 0 and made two edits.
    const result = store.replaceSession(created.id, {
      revision: 2,
      baseRevision: 0,
      saveId: 'tab-b-2',
      messages: [message({ id: 'from-b', mes: 'B.' })],
    });

    // The answer names the save that wrote revision 1, and nothing is written.
    expect(result).toEqual({
      kind: 'stale',
      conflict: { code: 'stale_revision', currentRevision: 1, currentSaveId: 'tab-a-1' },
    });
    const session = store.getSession(created.id)!;
    expect(session.revision).toBe(1);
    expect(session.messages.map((entry) => entry.id)).toEqual(['from-a']);
  });

  test('a redelivery of the save that wrote the revision acknowledges by its token', () => {
    const created = store.createSession({});
    // As the client sends it: the stored row keeps neither this name nor the persona, so
    // the content comparison alone would call this resend a different save.
    const input = {
      revision: 1,
      baseRevision: 0,
      saveId: 's1',
      messages: [message({ id: 'm1', name: 'User', is_user: true, persona_id: 'p1' })],
    };
    const first = saved(store.replaceSession(created.id, input));

    const again = saved(store.replaceSession(created.id, input));
    expect(again.revision).toBe(first.revision);
    // The same content under another save's token is not this save.
    expect(store.replaceSession(created.id, { ...input, saveId: 's2' }).kind).toBe('stale');
  });

  test('a save made from the stored revision lands and records its token', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        baseRevision: 0,
        saveId: 's1',
        messages: [],
      }),
    );
    saved(
      store.replaceSession(created.id, {
        revision: 3,
        baseRevision: 1,
        saveId: 's3',
        messages: [],
      }),
    );

    expect(
      store.replaceSession(created.id, { revision: 4, baseRevision: 1, messages: [] }),
    ).toEqual({
      kind: 'stale',
      conflict: { code: 'stale_revision', currentRevision: 3, currentSaveId: 's3' },
    });
  });

  test('a metadata patch clears the token: no queued save wrote its revision', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        baseRevision: 0,
        saveId: 's1',
        messages: [],
      }),
    );
    saved(store.patchSession(created.id, { revision: 2, title: 'Renamed' }));

    expect(
      store.replaceSession(created.id, { revision: 3, baseRevision: 1, messages: [] }),
    ).toEqual({
      kind: 'stale',
      conflict: { code: 'stale_revision', currentRevision: 2, currentSaveId: null },
    });
  });

  test('a repeat of the same revision with identical content succeeds — a retry is idempotent', () => {
    const created = store.createSession({});
    const first = saved(
      store.replaceSession(created.id, {
        revision: 1,
        title: 'Keeper',
        messages: [message({ id: 'm1', mes: 'Hi.' })],
      }),
    );

    const again = saved(
      store.replaceSession(created.id, {
        revision: 1,
        title: 'Keeper',
        messages: [message({ id: 'm1', mes: 'Hi.' })],
      }),
    );
    expect(again.revision).toBe(first.revision);
    expect(again.messages.map((entry) => entry.mes)).toEqual(['Hi.']);
  });

  test('the same revision with different content is stale', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, messages: [message({ mes: 'Hi.' })] }));

    const result = store.replaceSession(created.id, {
      revision: 1,
      messages: [message({ mes: 'Different.' })],
    });
    expect(result.kind).toBe('stale');
  });

  test('a stash change alone is enough to make the same revision stale', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, messages: [] }));

    expect(
      store.replaceSession(created.id, { revision: 1, stash: filledStash(), messages: [] }).kind,
    ).toBe('stale');
  });

  test('the finished card is recorded by the whole-session save, so it survives a reload', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        stash: filledStash(),
        finishedAvatar: 'Elowen.png',
        messages: [],
      }),
    );

    expect(store.getSession(created.id)!.finishedAvatar).toBe('Elowen.png');
    // And it is part of the document the idempotent retry compares.
    expect(
      store.replaceSession(created.id, {
        revision: 1,
        stash: filledStash(),
        finishedAvatar: 'Other.png',
        messages: [],
      }).kind,
    ).toBe('stale');
  });

  test('saving an unknown session is notFound, not a silent create', () => {
    expect(store.replaceSession('nope', { revision: 1, messages: [] })).toEqual({
      kind: 'notFound',
    });
    expect(store.patchSession('nope', { revision: 1 })).toEqual({ kind: 'notFound' });
  });
});

describe('patching', () => {
  test('a patch never rewrites the transcript', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, messages: [message({ mes: 'Kept.' })] }));

    const patched = saved(store.patchSession(created.id, { revision: 2, title: 'Renamed' }));
    expect(patched.title).toBe('Renamed');
    expect(patched.messages.map((entry) => entry.mes)).toEqual(['Kept.']);
  });

  test('recording the finished card leaves everything else alone', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, stash: filledStash(), messages: [] }));

    const patched = saved(
      store.patchSession(created.id, { revision: 2, finishedAvatar: 'Elowen.png' }),
    );
    expect(patched.finishedAvatar).toBe('Elowen.png');
    expect(patched.stash.description?.text).toBe('Tall and tired.');
  });

  test('an absent avatar leaves it alone; an explicit null clears it', () => {
    const created = store.createSession({});
    const withAvatar = saved(store.patchSession(created.id, { revision: 1, avatar: 'a.png' }));
    expect(withAvatar.avatar).toBe('a.png');

    const renamed = saved(store.patchSession(created.id, { revision: 2, title: 'Still here' }));
    expect(renamed.avatar).toBe('a.png');

    const cleared = saved(store.patchSession(created.id, { revision: 3, avatar: null }));
    expect(cleared.avatar).toBeNull();
  });

  test('a patch bumps `modified`, so the session list reorders', () => {
    const created = store.createSession({});
    const patched = saved(store.patchSession(created.id, { revision: 1, title: 'Moved' }));

    expect(patched.modified).toBeGreaterThanOrEqual(created.modified);
  });
});

describe('the avatar column and the revision counter', () => {
  // The regression these tests pin: the avatar routes used to patch at `read + 1`, minting a
  // revision from the *server's* counter while the client mints its next one from its own.
  // Drop artwork while a debounced save is in flight and both writes claim the same revision —
  // the client's save lands on a session the avatar patch already moved, and Finish dies with
  // "Session changed elsewhere." until the page is refreshed.
  test('an avatar write does not mint a revision, so a save in flight cannot collide with it', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 5, messages: [message({ mes: 'Hi.' })] }));

    const withAvatar = store.setSessionAvatar(created.id, 'a.png')!;
    expect(withAvatar.revision).toBe(5);

    // The client's own revision-6 save (its last edit, flush #1 of Finish) still lands…
    const saved6 = saved(
      store.replaceSession(created.id, { revision: 6, messages: [message({ mes: 'Edited.' })] }),
    );
    // …and does not clobber the artwork on the way through.
    expect(saved6.avatar).toBe('a.png');
  });

  test('clearing the avatar is the same revision-free write', () => {
    const created = store.createSession({});
    store.setSessionAvatar(created.id, 'a.png');
    saved(store.replaceSession(created.id, { revision: 1, messages: [] }));

    const cleared = store.setSessionAvatar(created.id, null)!;
    expect(cleared.avatar).toBeNull();
    expect(cleared.revision).toBe(1);
  });

  test('an avatar write still bumps `modified`, so lists and image caches move on', () => {
    const created = store.createSession({});

    const withAvatar = store.setSessionAvatar(created.id, 'a.png')!;
    expect(withAvatar.modified).toBeGreaterThanOrEqual(created.modified);
  });

  test('an avatar write on an unknown session is null, not a create', () => {
    expect(store.setSessionAvatar('nope', 'a.png')).toBeNull();
  });
});

describe('the transcript', () => {
  test('a message whose `mes` disagrees with its swipe slot is repaired on write', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        messages: [
          message({ id: 'm1', mes: 'What the reader saw.', swipes: ['stale'], swipe_id: 0 }),
        ],
      }),
    );

    const read = store.getSession(created.id)!;
    expect(read.messages[0]!.mes).toBe('What the reader saw.');
    expect(read.messages[0]!.swipes).toEqual(['What the reader saw.']);
    expect(read.messages[0]!.swipe_info).toHaveLength(1);
  });

  test('swipes and the selected index survive a round-trip', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        messages: [
          message({
            id: 'm1',
            mes: 'Second.',
            swipes: ['First.', 'Second.', 'Third.'],
            swipe_id: 1,
            swipe_info: [
              { send_date: 'a' },
              { send_date: 'b', extra: { model: 'gpt-5.6-sol' } },
              { send_date: 'c' },
            ],
          }),
        ],
      }),
    );

    const read = store.getSession(created.id)!.messages[0]!;
    expect(read.swipes).toEqual(['First.', 'Second.', 'Third.']);
    expect(read.swipe_id).toBe(1);
    expect(read.swipe_info?.[1]?.extra?.model).toBe('gpt-5.6-sol');
  });

  test('message order is preserved by position, not insertion luck', () => {
    const created = store.createSession({});
    saved(
      store.replaceSession(created.id, {
        revision: 1,
        messages: [
          message({ id: 'a', mes: 'one', is_user: true }),
          message({ id: 'b', mes: 'two' }),
          message({ id: 'c', mes: 'three', is_user: true }),
        ],
      }),
    );

    const read = store.getSession(created.id)!;
    expect(read.messages.map((entry) => entry.mes)).toEqual(['one', 'two', 'three']);
    expect(read.messages.map((entry) => entry.is_user)).toEqual([true, false, true]);
  });
});

describe('listing and deleting', () => {
  test('sessions list newest-first with a preview of the current swipe', () => {
    const first = store.createSession({ title: 'Older' });
    saved(
      store.replaceSession(first.id, {
        revision: 1,
        messages: [message({ mes: 'Hi.' }), message({ mes: 'The lamp room is cold.' })],
      }),
    );
    const second = store.createSession({ title: 'Newer' });
    // Both writes land in the same millisecond, so pin `modified` rather than assert on a
    // tie SQLite is free to break either way.
    database.exec(`UPDATE cocreator_sessions SET modified = 100 WHERE id = '${first.id}'`);
    database.exec(`UPDATE cocreator_sessions SET modified = 200 WHERE id = '${second.id}'`);

    const list = store.listSessions();
    expect(list.map((entry) => entry.title)).toEqual(['Newer', 'Older']);
    const older = list.find((entry) => entry.title === 'Older')!;
    expect(older.messageCount).toBe(2);
    expect(older.lastMessage).toBe('The lamp room is cold.');
  });

  test('an empty session lists with a blank preview rather than null', () => {
    store.createSession({});

    expect(store.listSessions()[0]!.lastMessage).toBe('');
  });

  test('the badge counts filled slots, using the same rule the panel does', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, stash: filledStash(), messages: [] }));

    // description + alternate_greetings + tags
    expect(store.listSessions()[0]!.stashedSlots).toBe(3);
  });

  test('deleting cascades the message rows', () => {
    const created = store.createSession({});
    saved(store.replaceSession(created.id, { revision: 1, messages: [message(), message()] }));
    expect(
      database
        .query<{ count: number }, []>('SELECT COUNT(*) AS count FROM cocreator_messages')
        .get()!.count,
    ).toBe(2);

    expect(store.deleteSession(created.id)).toBe(true);
    expect(store.getSession(created.id)).toBeNull();
    expect(
      database
        .query<{ count: number }, []>('SELECT COUNT(*) AS count FROM cocreator_messages')
        .get()!.count,
    ).toBe(0);
  });

  test('deleting an unknown session reports false', () => {
    expect(store.deleteSession('nope')).toBe(false);
  });
});

describe('repairing stored JSON', () => {
  test('a corrupt stash column reads as an empty stash rather than throwing', () => {
    const created = store.createSession({});
    database.exec(`UPDATE cocreator_sessions SET stash = 'not json' WHERE id = '${created.id}'`);

    expect(store.getSession(created.id)!.stash).toEqual(emptyStash());
  });

  test('example toggles default in, and unknown keys are dropped', () => {
    const selection = normalizeExamples({
      cards: ['a.png'],
      fields: { mes_example: true, creator_notes: true, bogus: true },
    });

    expect(selection.fields.mes_example).toBe(true);
    expect(selection.fields.creator_notes).toBe(true);
    expect(selection.fields.description).toBe(true);
    expect('bogus' in selection.fields).toBe(false);
    // Saved before creator notes existed: the missing key takes the default, never undefined.
    expect(normalizeExamples({ cards: [] }).fields.creator_notes).toBe(false);
  });

  test('a duplicate example is attached once', () => {
    expect(normalizeExamples({ cards: ['a.png', 'a.png', 'b.png'] }).cards).toEqual([
      'a.png',
      'b.png',
    ]);
  });

  test('an absent session override stays absent, so it keeps following the app setting', () => {
    expect(normalizeSessionSettings({})).toEqual({});
    expect(normalizeSessionSettings({ model: 42, presetId: 'p1' })).toEqual({
      presetId: 'p1',
    });
    // Null is a real value for the preset — "use the active preset" — and must survive.
    expect(normalizeSessionSettings({ presetId: null })).toEqual({ presetId: null });
  });

  test('blank prompts and malformed model overrides are discarded', () => {
    expect(
      normalizeSessionSettings({
        systemPrompt: '   ',
        analysisPrompt: '',
        model: { connectionId: 'c1', modelId: '   ' },
      }),
    ).toEqual({});
  });

  test('a session keeps its model even when the connection is gone', () => {
    // Resolving it reports the missing connection; normalising must not quietly drop it.
    expect(normalizeSessionSettings({ model: { connectionId: 'gone', modelId: 'm' } })).toEqual({
      model: { connectionId: 'gone', modelId: 'm' },
    });
  });
});

describe('schema', () => {
  test('createSchema is idempotent — running it twice keeps the sessions', () => {
    const created = store.createSession({ title: 'Survivor' });

    createSchema(database);

    expect(store.getSession(created.id)?.title).toBe('Survivor');
  });
});

describe('reassigning the seed card', () => {
  function seededSession(seedAvatar: string): string {
    return store.createSession({ seedAvatar }).id;
  }

  test('a rename repoints every session seeded from the old card', () => {
    const seeded = seededSession('Mika.png');
    const blank = store.createSession({}).id;

    expect(store.reassignSeedCard('Mika.png', 'Mika2.png')).toBe(1);

    expect(store.getSession(seeded)?.seedAvatar).toBe('Mika2.png');
    expect(store.getSession(blank)?.seedAvatar).toBeNull();
  });

  test('a null detaches the seed rather than naming a card nothing can load', () => {
    const seeded = seededSession('Mika.png');

    expect(store.reassignSeedCard('Mika.png', null)).toBe(1);

    expect(store.getSession(seeded)?.seedAvatar).toBeNull();
  });

  test('the session keeps its revision, so an open client is not forced into a conflict', () => {
    const seeded = seededSession('Mika.png');
    const before = store.getSession(seeded)!.revision;

    store.reassignSeedCard('Mika.png', 'Mika2.png');

    expect(store.getSession(seeded)?.revision).toBe(before);
  });
});

describe('reassigning an attached example card', () => {
  function sessionWith(cards: string[]): string {
    const created = store.createSession({});
    const saved = store.patchSession(created.id, {
      revision: created.revision + 1,
      examples: { cards, fields: {} as never },
    });
    expect(saved.kind).toBe('saved');
    return created.id;
  }

  test('a rename repoints only the sessions that attached the old card', () => {
    const attached = sessionWith(['Mika.png', 'Niamh.png']);
    const untouched = sessionWith(['Niamh.png']);

    expect(store.reassignExampleCard('Mika.png', 'Mika2.png')).toBe(1);

    expect(store.getSession(attached)?.examples.cards).toEqual(['Mika2.png', 'Niamh.png']);
    expect(store.getSession(untouched)?.examples.cards).toEqual(['Niamh.png']);
  });

  test('a null detaches the card rather than leaving a name nothing can load', () => {
    const attached = sessionWith(['Mika.png', 'Niamh.png']);

    expect(store.reassignExampleCard('Mika.png', null)).toBe(1);

    expect(store.getSession(attached)?.examples.cards).toEqual(['Niamh.png']);
  });

  test('a rename onto an already-attached card does not list it twice', () => {
    const attached = sessionWith(['Mika.png', 'Niamh.png']);

    store.reassignExampleCard('Mika.png', 'Niamh.png');

    expect(store.getSession(attached)?.examples.cards).toEqual(['Niamh.png']);
  });

  test('the session keeps its revision, so an open client is not forced into a conflict', () => {
    const attached = sessionWith(['Mika.png']);
    const before = store.getSession(attached)!.revision;

    store.reassignExampleCard('Mika.png', 'Mika2.png');

    expect(store.getSession(attached)?.revision).toBe(before);
  });
});
