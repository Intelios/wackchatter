/**
 * Character Co-Creator session storage.
 *
 * The same shape as `chats.ts` and for the same reasons: one whole-session write guarded by
 * a monotonic revision, and every message repaired through `shared/chat/message.ts` on the
 * way in, so an inconsistent row is impossible to store even if a client tries.
 *
 * Two deliberate differences from the chat store, both worth keeping:
 *
 *  - **A delete writes no backup.** A chat transcript is irreplaceable, which is why
 *    `deleteChat` fills the trash bin. A design session is a scratchpad whose product — the
 *    card — already exists on disk once Finish has run. Backing these up would fill
 *    `data/backups/` with working notes. Do not "fix" the asymmetry.
 *  - **No `name` column on messages.** A session has exactly two speakers, so the label is
 *    UI text rather than per-row data. `normalizeState` still wants one, so the reader
 *    supplies a constant and the writer drops it.
 */

import type { Database } from 'bun:sqlite';
import { fromChatMessage, normalizeState, toChatMessage } from '../../shared/chat/message.ts';
import {
  type CompactionState,
  createCompactionState,
  normalizeCompaction,
} from '../../shared/cocreator/compaction.ts';
import { normalizeSideSettings } from '../../shared/cocreator/sideChat.ts';
import { emptyStash, normalizeStash, stashedSlotCount } from '../../shared/cocreator/stash.ts';
import { normalizeModelRef } from '../../shared/models/slots.ts';
import type { ChatMessage, StaleChatRevision } from '../../shared/types/chat.ts';
import {
  type CardStash,
  type CocreatorCardBaseline,
  type CocreatorPublication,
  type CocreatorSession,
  type CocreatorSessionSummary,
  type CocreatorSideChat,
  DEFAULT_EXAMPLE_FIELDS,
  type ExampleFields,
  type ExampleSelection,
  type SessionModelSettings,
} from '../../shared/types/cocreator.ts';
import { getDb } from './db.ts';

/**
 * The label rows are read back under.
 *
 * Not stored, and not the client's `DESIGNER_NAME` / `ASSISTANT_NAME` either — those are the
 * display strings. `normalizeState` requires a non-empty name; nothing downstream of the
 * store reads it, because the transcript renders from `is_user`.
 */
const ROW_NAME = 'message';

interface SessionRow {
  id: string;
  title: string;
  created: number;
  modified: number;
  revision: number;
  stash: string;
  examples: string;
  settings: string;
  compaction: string;
  avatar: string | null;
  finished_avatar: string | null;
  seed_avatar: string | null;
  side_chat: string | null;
  baseline: string | null;
  target_avatar: string | null;
  portrait_changed: number;
  publication_id: string | null;
  /** Token of the whole-session save that wrote this revision; see db.ts. */
  save_token: string | null;
}

interface MessageRow {
  id: string;
  position: number;
  is_user: number;
  swipe_id: number;
  swipes: string;
  swipe_info: string;
}

export type CocreatorSaveResult =
  | { kind: 'saved'; session: CocreatorSession }
  | { kind: 'notFound' }
  | { kind: 'stale'; conflict: StaleChatRevision };

export interface CocreatorPatch {
  revision: number;
  title?: string;
  stash?: CardStash;
  examples?: ExampleSelection;
  settings?: SessionModelSettings;
  /** Explicit null clears it; absent leaves it alone. */
  avatar?: string | null;
  finishedAvatar?: string | null;
  baseline?: CocreatorCardBaseline | null;
  publication?: CocreatorPublication | null;
}

export interface CocreatorStore {
  listSessions(): CocreatorSessionSummary[];
  getSession(id: string): CocreatorSession | null;
  /**
   * The card a session was seeded from (the Studio's handoff), or nothing for a blank one.
   *
   * Write-once: this is the column's only writer outside the reference cascade, and the
   * whole-session UPDATE statement never mentions it, so every later save preserves it. That
   * keeps origin provenance independent of the current save target.
   */
  createSession(input: {
    id?: string;
    title?: string;
    seedAvatar?: string | null;
    stash?: CardStash;
    baseline?: CocreatorCardBaseline | null;
    avatar?: string | null;
  }): CocreatorSession;
  /**
   * Whole-session write: the only path that changes messages.
   *
   * With `baseRevision` it is a compare-and-swap: a save above the stored revision lands
   * only while the row still holds `baseRevision`, so a tab cannot replace a session
   * another tab saved since it loaded. `saveId` is recorded with the revision it writes:
   * a redelivery carrying it acknowledges, and a stale answer names it. The route always
   * sends both; callers that own the row outright (tests) may omit them.
   */
  replaceSession(
    id: string,
    input: {
      revision: number;
      baseRevision?: number;
      saveId?: string;
      title?: string;
      stash?: CardStash;
      examples?: ExampleSelection;
      settings?: SessionModelSettings;
      finishedAvatar?: string | null;
      baseline?: CocreatorCardBaseline | null;
      publication?: CocreatorPublication | null;
      messages: ChatMessage[];
      sideChat?: CocreatorSideChat | null;
      compaction?: CompactionState;
    },
  ): CocreatorSaveResult;
  /** Metadata-only write. Never touches the transcript. */
  patchSession(id: string, patch: CocreatorPatch): CocreatorSaveResult;
  /**
   * Write the avatar column without touching the revision counter.
   *
   * The avatar routes are the column's only writer, and `replaceSession` preserves whatever
   * is there (`commit` writes `existing.avatar`), so the two write families commute — there
   * is nothing for a revision to arbitrate. Minting one here anyway used to collide with the
   * client's own next revision whenever artwork landed while a debounced save was in flight,
   * and the client's Finish flush then died on a 409 it had no way to rebase from. The same
   * reasoning as `reassignExampleCard`'s deliberately missing bump, minus the "repair"
   * qualifier: this is a user edit, but one the revision counter cannot see on either side.
   */
  setSessionAvatar(id: string, avatar: string | null): CocreatorSession | null;
  deleteSession(id: string): boolean;
  /**
   * Repoint (or drop, for a null) an attached example card across every session.
   *
   * Sessions hold avatar filenames, so a character rename strands them exactly as it would
   * strand a chat's `character_id` — hence the same cascade, and for the same reason the
   * chat store's `reassignCharacter` exists. Returns how many sessions changed.
   */
  reassignExampleCard(oldAvatar: string, newAvatar: string | null): number;
  /**
   * Repoint (or detach, for a null) the seed card across every session.
   *
   * Repairs the origin, target and finished-card references without a revision bump.
   * Ordinary document saves preserve the authoritative target; a new publication id is
   * the only way to change it. Deleting a card leaves the full baseline and artwork intact.
   */
  reassignSeedCard(oldAvatar: string, newAvatar: string | null): number;
}

function parseJson<T>(raw: string, fallback: T): T {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

/** Wire messages repair through fromChatMessage; stored swipes never duplicate `mes`. */
function normalizeSideChat(raw: unknown): CocreatorSideChat | null {
  if (!raw || typeof raw !== 'object') return null;
  const value = raw as CocreatorSideChat;
  const snapshot = value.snapshot;
  if (
    !snapshot ||
    typeof snapshot.systemPrompt !== 'string' ||
    typeof snapshot.exampleBlock !== 'string' ||
    !Number.isFinite(snapshot.capturedAt) ||
    !Array.isArray(snapshot.messages)
  )
    return null;
  return {
    compaction: normalizeCompaction(value.compaction),
    snapshot: {
      capturedAt: snapshot.capturedAt,
      systemPrompt: snapshot.systemPrompt,
      exampleBlock: snapshot.exampleBlock,
      ...(typeof snapshot.draftBlock === 'string' ? { draftBlock: snapshot.draftBlock } : {}),
      messages: snapshot.messages
        .filter(
          (m) =>
            m && (m.role === 'user' || m.role === 'assistant') && typeof m.content === 'string',
        )
        .map(({ role, content }) => ({ role, content })),
    },
    settings: normalizeSideSettings(value.settings),
    messages: (Array.isArray(value.messages) ? value.messages : [])
      .filter((m) => m && typeof m.id === 'string')
      .map((m) =>
        toChatMessage(
          typeof m.mes === 'string'
            ? fromChatMessage(m)
            : normalizeState({ ...m, name: m.name || ROW_NAME }),
        ),
      ),
  };
}

function encodeSideChat(value: CocreatorSideChat | null): string | null {
  return value ? JSON.stringify({ ...value, messages: value.messages.map(fromChatMessage) }) : null;
}

/** Repair an examples selection: unknown keys dropped, missing toggles defaulted. */
export function normalizeExamples(raw: unknown): ExampleSelection {
  const value = (raw ?? {}) as Partial<ExampleSelection>;
  const cards = Array.isArray(value.cards)
    ? value.cards.filter((card): card is string => typeof card === 'string' && card.length > 0)
    : [];
  const stored = (value.fields ?? {}) as Partial<ExampleFields>;
  const fields = { ...DEFAULT_EXAMPLE_FIELDS } as ExampleFields;
  for (const key of Object.keys(DEFAULT_EXAMPLE_FIELDS) as (keyof ExampleFields)[]) {
    if (typeof stored[key] === 'boolean') fields[key] = stored[key];
  }
  // De-duplicated: attaching the same card twice would double its tokens for nothing.
  return { cards: [...new Set(cards)], fields };
}

/**
 * Repair per-session overrides.
 *
 * Absence is meaningful — it means "follow the app setting" — so a key is only kept when it
 * is actually present and of the right type. A session's model ref is kept even when its
 * connection has since been deleted: resolving it says so, rather than the session quietly
 * moving to another model. Writing a null for a missing key would silently
 * pin the session to today's default.
 */
export function normalizeSessionSettings(raw: unknown): SessionModelSettings {
  if (!raw || typeof raw !== 'object') return {};
  const value = raw as Record<string, unknown>;
  const settings: SessionModelSettings = {};
  for (const key of ['outputTokens', 'contextTokens'] as const) {
    const limit = value[key];
    if (typeof limit === 'number' && Number.isSafeInteger(limit) && limit > 0 && limit <= 2097152) {
      settings[key] = limit;
    }
  }
  const model = normalizeModelRef(value.model);
  if (model) settings.model = model;
  if (typeof value.presetId === 'string' || value.presetId === null) {
    settings.presetId = value.presetId as string | null;
  }
  if (typeof value.systemPrompt === 'string' && value.systemPrompt.trim()) {
    settings.systemPrompt = value.systemPrompt;
  }
  if (typeof value.analysisPrompt === 'string' && value.analysisPrompt.trim()) {
    settings.analysisPrompt = value.analysisPrompt;
  }
  return settings;
}

function rowToMessage(row: MessageRow): ChatMessage {
  return toChatMessage(
    normalizeState({
      id: row.id,
      name: ROW_NAME,
      is_user: row.is_user === 1,
      is_system: false,
      swipes: parseJson<string[]>(row.swipes, ['']),
      swipe_id: row.swipe_id,
      swipe_info: parseJson(row.swipe_info, []),
    }),
  );
}

export function createCocreatorStore(database: Database): CocreatorStore {
  const statements = {
    insertSession: database.query(
      `INSERT INTO cocreator_sessions
         (id, title, created, modified, revision, stash, examples, settings, compaction, avatar,
          finished_avatar, seed_avatar, target_avatar, baseline)
       VALUES ($id, $title, $created, $modified, $revision, $stash, $examples, $settings, $compaction, $avatar,
               NULL, $seedAvatar, $seedAvatar, $baseline)`,
    ),
    selectSession: database.query<SessionRow, [string]>(
      'SELECT * FROM cocreator_sessions WHERE id = ?',
    ),
    selectSaveToken: database.query<Pick<SessionRow, 'save_token'>, [string]>(
      'SELECT save_token FROM cocreator_sessions WHERE id = ?',
    ),
    // seed_avatar is deliberately absent: whole-session writes preserve it by omission, so
    // the column stays whatever creation and the reference cascade last made it.
    updateSession: database.query(
      `UPDATE cocreator_sessions
          SET title = $title, stash = $stash, examples = $examples, settings = $settings, compaction = $compaction,
              avatar = $avatar, finished_avatar = $finishedAvatar,
              modified = $modified, revision = $revision, side_chat = $sideChat,
              baseline = $baseline, target_avatar = $targetAvatar,
              portrait_changed = $portraitChanged, publication_id = $publicationId,
              save_token = $saveToken
        WHERE id = $id`,
    ),
    deleteSession: database.query('DELETE FROM cocreator_sessions WHERE id = ?'),

    selectMessages: database.query<MessageRow, [string]>(
      'SELECT * FROM cocreator_messages WHERE session_id = ? ORDER BY position ASC',
    ),
    deleteMessages: database.query('DELETE FROM cocreator_messages WHERE session_id = ?'),
    selectAllExamples: database.query<{ id: string; examples: string }, []>(
      'SELECT id, examples FROM cocreator_sessions',
    ),
    updateExamples: database.query(
      'UPDATE cocreator_sessions SET examples = $examples WHERE id = $id',
    ),
    updateSeedAvatar: database.query(
      `UPDATE cocreator_sessions
         SET seed_avatar = CASE WHEN seed_avatar = $old THEN $seedAvatar ELSE seed_avatar END,
             target_avatar = CASE WHEN target_avatar = $old THEN $seedAvatar ELSE target_avatar END,
             finished_avatar = CASE WHEN finished_avatar = $old THEN $seedAvatar ELSE finished_avatar END
       WHERE seed_avatar = $old OR target_avatar = $old OR finished_avatar = $old`,
    ),
    insertMessage: database.query(
      `INSERT INTO cocreator_messages
         (session_id, id, position, is_user, swipe_id, swipes, swipe_info)
       VALUES ($sessionId, $id, $position, $isUser, $swipeId, $swipes, $swipeInfo)`,
    ),
  };

  // The current swipe's text as the preview, taken live rather than denormalised into a
  // column that could disagree with the message it summarises — same as the chat store.
  const listAll = database.query<
    Omit<CocreatorSessionSummary, 'stashedSlots'> & {
      lastMessage: string | null;
      stash: string;
    },
    []
  >(`
    SELECT s.id, s.title, s.created, s.modified, s.avatar,
      s.finished_avatar AS finishedAvatar, s.stash,
      (SELECT COUNT(*) FROM cocreator_messages m WHERE m.session_id = s.id) AS messageCount,
      (SELECT substr(json_extract(m.swipes, '$[' || m.swipe_id || ']'), 1, 200)
         FROM cocreator_messages m WHERE m.session_id = s.id
        ORDER BY m.position DESC LIMIT 1) AS lastMessage
    FROM cocreator_sessions s
    ORDER BY s.modified DESC`);

  function writeMessages(sessionId: string, messages: ChatMessage[]): void {
    statements.deleteMessages.run(sessionId);

    messages.forEach((message, position) => {
      // Repair on the way in, so the row can only ever hold a consistent message.
      const state = fromChatMessage(message);
      statements.insertMessage.run({
        $sessionId: sessionId,
        $id: state.id,
        $position: position,
        $isUser: state.is_user ? 1 : 0,
        $swipeId: state.swipe_id,
        $swipes: JSON.stringify(state.swipes),
        $swipeInfo: JSON.stringify(state.swipe_info),
      });
    });
  }

  function readSession(id: string): CocreatorSession | null {
    const row = statements.selectSession.get(id);
    if (!row) return null;

    return {
      id: row.id,
      title: row.title,
      created: row.created,
      modified: row.modified,
      revision: row.revision,
      stash: normalizeStash(parseJson<unknown>(row.stash, null)),
      examples: normalizeExamples(parseJson<unknown>(row.examples, null)),
      settings: normalizeSessionSettings(parseJson<unknown>(row.settings, null)),
      compaction: normalizeCompaction(parseJson<unknown>(row.compaction, null)),
      avatar: row.avatar,
      finishedAvatar: row.finished_avatar,
      seedAvatar: row.seed_avatar,
      baseline: parseJson<CocreatorCardBaseline | null>(row.baseline ?? 'null', null),
      targetAvatar: row.target_avatar,
      portraitChanged: row.portrait_changed === 1,
      publication: row.publication_id
        ? { id: row.publication_id, avatar: row.target_avatar }
        : null,
      messages: statements.selectMessages.all(id).map(rowToMessage),
      sideChat: normalizeSideChat(parseJson<unknown>(row.side_chat ?? 'null', null)),
    };
  }

  function normalizeMessages(messages: ChatMessage[]): ChatMessage[] {
    return messages.map((message) => toChatMessage(fromChatMessage(message)));
  }

  /**
   * Write the merged session row. Callers have already resolved the revision race.
   * `saveToken` is the whole-session save writing this revision, or null for any other
   * write, so the column only ever names the save that set the current revision.
   */
  function commit(
    id: string,
    // seedAvatar is omitted on purpose: it is write-once at creation and never part of a
    // whole-session save — the UPDATE statement preserves the column by not naming it.
    next: Omit<CocreatorSession, 'messages' | 'created' | 'modified' | 'seedAvatar'>,
    saveToken: string | null,
  ): void {
    statements.updateSession.run({
      $id: id,
      $title: next.title,
      $stash: JSON.stringify(next.stash),
      $examples: JSON.stringify(next.examples),
      $settings: JSON.stringify(next.settings),
      $compaction: JSON.stringify(next.compaction),
      $avatar: next.avatar,
      $finishedAvatar: next.finishedAvatar,
      $modified: Date.now(),
      $revision: next.revision,
      $sideChat: encodeSideChat(next.sideChat),
      $baseline: next.baseline ? JSON.stringify(next.baseline) : null,
      $targetAvatar: next.targetAvatar,
      $portraitChanged: Number(next.portraitChanged),
      $publicationId: next.publication?.id ?? null,
      $saveToken: saveToken,
    });
  }

  /**
   * The revision race, resolved identically for both write paths.
   *
   * Below the stored revision is always stale. At it, a redelivery of the save that wrote
   * it (same `saveId`) or byte-identical content acknowledges, so a duplicate retry is
   * idempotent rather than an error; anything else is stale. Above it, the save wins only
   * if it was made from the stored revision (`baseRevision`, when given): a higher number
   * proves nothing, since every tab counts revisions from the session it loaded.
   *
   * A stale answer names the save that wrote the stored revision, so a client can tell its
   * own lost save from another tab's.
   */
  function checkRevision(
    existing: CocreatorSession,
    input: { revision: number; baseRevision?: number; saveId?: string },
    identical: () => boolean,
  ): CocreatorSaveResult | null {
    const token = statements.selectSaveToken.get(existing.id)?.save_token ?? null;
    const stale: CocreatorSaveResult = {
      kind: 'stale',
      conflict: {
        code: 'stale_revision',
        currentRevision: existing.revision,
        currentSaveId: token,
      },
    };
    if (input.revision < existing.revision) return stale;
    if (input.revision === existing.revision) {
      if ((token !== null && token === input.saveId) || identical()) {
        return { kind: 'saved', session: existing };
      }
      return stale;
    }
    if (input.baseRevision !== undefined && input.baseRevision !== existing.revision) return stale;
    return null;
  }

  const saveWholeSession = database.transaction(
    (
      id: string,
      input: {
        revision: number;
        baseRevision?: number;
        saveId?: string;
        title?: string;
        stash?: CardStash;
        examples?: ExampleSelection;
        settings?: SessionModelSettings;
        finishedAvatar?: string | null;
        baseline?: CocreatorCardBaseline | null;
        publication?: CocreatorPublication | null;
        messages: ChatMessage[];
        sideChat?: CocreatorSideChat | null;
        compaction?: CompactionState;
      },
    ): CocreatorSaveResult => {
      const existing = readSession(id);
      if (!existing) return { kind: 'notFound' };

      const title = input.title?.trim() || existing.title;
      const stash = input.stash ? normalizeStash(input.stash) : existing.stash;
      const examples = input.examples ? normalizeExamples(input.examples) : existing.examples;
      const settings = input.settings
        ? normalizeSessionSettings(input.settings)
        : existing.settings;
      const messages = normalizeMessages(input.messages);
      const compaction =
        input.compaction === undefined
          ? existing.compaction
          : normalizeCompaction(input.compaction);
      const sideChat =
        input.sideChat === undefined ? existing.sideChat : normalizeSideChat(input.sideChat);
      // Absent means "keep what is there" — a whole-session save that predates the field, or
      // one the client has no reason to change, must not clear the recording.
      const newPublication =
        input.publication && input.publication.id !== existing.publication?.id
          ? input.publication
          : null;
      const publication = newPublication ?? existing.publication;
      const targetAvatar = newPublication ? newPublication.avatar : existing.targetAvatar;
      const baseline = input.baseline === undefined ? existing.baseline : input.baseline;
      const finishedAvatar = publication
        ? targetAvatar
        : input.finishedAvatar === undefined
          ? existing.finishedAvatar
          : input.finishedAvatar;

      const conflict = checkRevision(
        existing,
        input,
        () =>
          title === existing.title &&
          finishedAvatar === existing.finishedAvatar &&
          publication?.id === existing.publication?.id &&
          JSON.stringify(baseline) === JSON.stringify(existing.baseline) &&
          JSON.stringify(stash) === JSON.stringify(existing.stash) &&
          JSON.stringify(examples) === JSON.stringify(existing.examples) &&
          JSON.stringify(settings) === JSON.stringify(existing.settings) &&
          JSON.stringify(sideChat) === JSON.stringify(existing.sideChat) &&
          JSON.stringify(compaction) === JSON.stringify(existing.compaction) &&
          JSON.stringify(messages) === JSON.stringify(existing.messages),
      );
      if (conflict) return conflict;

      commit(
        id,
        {
          id,
          title,
          revision: input.revision,
          stash,
          examples,
          settings,
          avatar: existing.avatar,
          finishedAvatar,
          baseline,
          targetAvatar,
          publication,
          portraitChanged: newPublication ? false : existing.portraitChanged,
          sideChat,
          compaction,
        },
        input.saveId ?? null,
      );
      writeMessages(id, messages);
      return { kind: 'saved', session: readSession(id)! };
    },
  );

  const savePatch = database.transaction(
    (id: string, patch: CocreatorPatch): CocreatorSaveResult => {
      const existing = readSession(id);
      if (!existing) return { kind: 'notFound' };

      const title = patch.title?.trim() || existing.title;
      const stash = patch.stash ? normalizeStash(patch.stash) : existing.stash;
      const examples = patch.examples ? normalizeExamples(patch.examples) : existing.examples;
      const settings = patch.settings
        ? normalizeSessionSettings(patch.settings)
        : existing.settings;
      // Explicit null clears; absent leaves alone. `undefined` and `null` mean different
      // things here, so neither may be collapsed into the other.
      const avatar = patch.avatar === undefined ? existing.avatar : patch.avatar;
      const finishedAvatar =
        patch.finishedAvatar === undefined ? existing.finishedAvatar : patch.finishedAvatar;
      const baseline = patch.baseline === undefined ? existing.baseline : patch.baseline;

      const conflict = checkRevision(
        existing,
        { revision: patch.revision },
        () =>
          title === existing.title &&
          avatar === existing.avatar &&
          finishedAvatar === existing.finishedAvatar &&
          JSON.stringify(baseline) === JSON.stringify(existing.baseline) &&
          JSON.stringify(stash) === JSON.stringify(existing.stash) &&
          JSON.stringify(examples) === JSON.stringify(existing.examples) &&
          JSON.stringify(settings) === JSON.stringify(existing.settings),
      );
      if (conflict) return conflict;

      commit(
        id,
        {
          id,
          title,
          revision: patch.revision,
          sideChat: existing.sideChat,
          compaction: existing.compaction,
          stash,
          examples,
          settings,
          avatar,
          finishedAvatar,
          baseline,
          targetAvatar: existing.targetAvatar,
          publication: existing.publication,
          portraitChanged: existing.portraitChanged,
        },
        null,
      );
      return { kind: 'saved', session: readSession(id)! };
    },
  );

  /*
   * Deliberately no revision bump, matching `chatStore().reassignCharacter`: this is a
   * repair of a reference the user never edited, not a change to their session, and
   * bumping would 409 every client that happens to have the session open.
   */
  const reassignExampleCard = database.transaction(
    (oldAvatar: string, newAvatar: string | null): number => {
      let changed = 0;
      for (const row of statements.selectAllExamples.all()) {
        const examples = normalizeExamples(parseJson<unknown>(row.examples, null));
        if (!examples.cards.includes(oldAvatar)) continue;
        const cards =
          newAvatar === null
            ? examples.cards.filter((card) => card !== oldAvatar)
            : // De-duplicated: a rename onto a name already attached must not list it twice.
              [...new Set(examples.cards.map((card) => (card === oldAvatar ? newAvatar : card)))];
        statements.updateExamples.run({
          $id: row.id,
          $examples: JSON.stringify({ ...examples, cards }),
        });
        changed += 1;
      }
      return changed;
    },
  );

  /*
   * Deliberately no revision bump, and for the same reason as `reassignExampleCard`: this is
   * a repair of a reference the user never edited, not a change to their session.
   */
  const reassignSeedCard = database.transaction((oldAvatar: string, newAvatar: string | null) => {
    return statements.updateSeedAvatar.run({ $old: oldAvatar, $seedAvatar: newAvatar }).changes;
  });

  /** The avatar write behind the upload/clear routes. See the interface for the discipline. */
  const setSessionAvatar = database.transaction(
    (id: string, avatar: string | null): CocreatorSession | null => {
      const existing = readSession(id);
      if (!existing) return null;

      database
        .query(
          'UPDATE cocreator_sessions SET avatar = ?, portrait_changed = 1, modified = ? WHERE id = ?',
        )
        .run(avatar, Date.now(), id);
      return readSession(id);
    },
  );

  return {
    listSessions(): CocreatorSessionSummary[] {
      return listAll.all().map((row) => {
        const { stash, ...rest } = row;
        return {
          ...rest,
          // json_extract returns null for an empty session; the summary promises a string.
          lastMessage: rest.lastMessage ?? '',
          stashedSlots: stashedSlotCount(normalizeStash(parseJson<unknown>(stash, null))),
        };
      });
    },

    getSession: readSession,

    createSession(input): CocreatorSession {
      const now = Date.now();
      const id = input.id ?? crypto.randomUUID();

      statements.insertSession.run({
        $id: id,
        $title: input.title?.trim() || 'Untitled session',
        $created: now,
        $modified: now,
        $revision: 0,
        $stash: JSON.stringify(input.stash ? normalizeStash(input.stash) : emptyStash()),
        $examples: JSON.stringify({ cards: [], fields: { ...DEFAULT_EXAMPLE_FIELDS } }),
        $settings: '{}',
        $compaction: JSON.stringify(createCompactionState()),
        $seedAvatar: input.seedAvatar ?? null,
        $baseline: input.baseline ? JSON.stringify(input.baseline) : null,
        $avatar: input.avatar ?? null,
      });

      return readSession(id)!;
    },

    replaceSession(id, input): CocreatorSaveResult {
      return saveWholeSession(id, input);
    },

    patchSession(id, patch): CocreatorSaveResult {
      return savePatch(id, patch);
    },

    setSessionAvatar,

    deleteSession(id): boolean {
      // No backup, deliberately — see the file header. Messages go with it via
      // ON DELETE CASCADE, which only fires because openDatabase sets foreign_keys on the
      // connection.
      return statements.deleteSession.run(id).changes > 0;
    },

    reassignExampleCard,
    reassignSeedCard,
  };
}

let store: CocreatorStore | null = null;

/** The application session store. Tests build their own against an in-memory database. */
export function cocreatorStore(): CocreatorStore {
  if (!store) store = createCocreatorStore(getDb());
  return store;
}

/**
 * Drop the memoized store, so the next call rebuilds it against the current data directory.
 *
 * It holds prepared statements bound to one connection, so `quiesce()` must call this
 * *before* `closeDatabase()` — the same ordering, and the same reason, as `resetChatStore`.
 */
export function resetCocreatorStore(): void {
  store = null;
}
