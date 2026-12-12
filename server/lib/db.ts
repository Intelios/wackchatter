/**
 * SQLite connection and schema.
 *
 * Chats are ours and deliberately not portable, so unlike cards and presets there is no
 * external format to honour — only the shape that makes the message model cheap to query.
 */

import { Database } from 'bun:sqlite';
import { existsSync, unlinkSync } from 'node:fs';
import { LibraryTooOldError, MIN_SCHEMA_VERSION, schemaVersionOf } from './libraryVersion.ts';
import { detectCloudProvider } from './location.ts';
import { PATHS } from './paths.ts';

/**
 * Bumped whenever the schema below grows. 3.0 opens 2.3's schema (14) unchanged; a bump
 * needs a matching step in upgrade.ts, since `CREATE TABLE IF NOT EXISTS` never evolves an
 * existing table.
 */
export const SCHEMA_VERSION = 18;

const SCHEMA = `
CREATE TABLE IF NOT EXISTS chats (
  id           TEXT    PRIMARY KEY,
  character_id TEXT,
  kind         TEXT    NOT NULL DEFAULT 'direct',
  title        TEXT    NOT NULL,
  created      INTEGER NOT NULL,
  modified     INTEGER NOT NULL,
  revision     INTEGER NOT NULL DEFAULT 0,
  -- Token of the incremental save that set this revision. A redelivered save carries
  -- the same token, so it can acknowledge instead of writing twice — or conflicting
  -- with itself. NULL on rows no protocol save has written (creates, migrations).
  save_token   TEXT,
  metadata     TEXT    NOT NULL DEFAULT '{}'
);

CREATE INDEX IF NOT EXISTS idx_chats_character ON chats(character_id, modified DESC);

-- One row per message. Swipes stay a JSON column rather than their own table: nothing
-- ever queries across swipes, and keeping them in the row means the array and the index
-- that selects from it update together in a single write.
CREATE TABLE IF NOT EXISTS messages (
  chat_id    TEXT    NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
  id         TEXT    NOT NULL,
  position   INTEGER NOT NULL,
  name       TEXT    NOT NULL,
  is_user    INTEGER NOT NULL,
  is_system  INTEGER NOT NULL,
  -- Which memory hid this message, or NULL when a person did. Only meaningful alongside
  -- is_system; it is what lets deleting a memory reveal its own messages without also
  -- undoing an overlapping manual /hide.
  hidden_by  TEXT,
  -- The persona a user message was sent as. NULL means "speaker not recorded"; an empty
  -- string is the explicit "sent with no persona", so the two states cannot collapse.
  persona_id TEXT,
  swipe_id   INTEGER NOT NULL DEFAULT 0,
  swipes     TEXT    NOT NULL,
  swipe_info TEXT    NOT NULL,
  PRIMARY KEY (chat_id, id)
) WITHOUT ROWID;

CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_order ON messages(chat_id, position);

CREATE TABLE IF NOT EXISTS meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS nexus_embeddings (
  chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
  document_id TEXT NOT NULL,
  model TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  vector BLOB NOT NULL,
  PRIMARY KEY(chat_id, document_id, model)
) WITHOUT ROWID;

-- Character Co-Creator: a design conversation and the card fields stashed out of it.
-- Deliberately NOT the chats table: a session has no character, is never backed up on
-- delete, and must not appear in the recent-chats list or the per-character picker.
CREATE TABLE IF NOT EXISTS cocreator_sessions (
  id              TEXT    PRIMARY KEY,
  title           TEXT    NOT NULL,
  created         INTEGER NOT NULL,
  modified        INTEGER NOT NULL,
  revision        INTEGER NOT NULL DEFAULT 0,
  -- CardStash: a partial CardDataV2 plus per-slot provenance. See shared/cocreator/stash.ts.
  stash           TEXT    NOT NULL DEFAULT '{"alternate_greetings":[],"tags":[]}',
  -- {cards: string[] (avatar filenames), fields: Record<ExampleField, boolean>}
  examples        TEXT    NOT NULL DEFAULT '{"cards":[],"fields":{}}',
  -- Per-session overrides of AppSettings.coCreator. A missing key follows the app setting.
  settings        TEXT    NOT NULL DEFAULT '{}',
  compaction      TEXT    NOT NULL DEFAULT '{}',
  -- Filename under data/cocreator/avatars, or NULL. Bytes never live in this database.
  avatar          TEXT,
  -- The card this session produced, once Finish has run. Kept rather than deleting the
  -- session: the transcript is the reasoning behind the card and is worth going back to.
  finished_avatar TEXT,
  -- The card this session was seeded from (the Studio handoff), or NULL. Write-once at
  -- creation: the whole-session update statement never mentions it, so saves preserve it,
  -- and only the reference cascade (rename/delete) or row deletion ever changes it.
  seed_avatar     TEXT,
  -- Frozen main context and the side scratchpad's canonical swipes/settings.
  side_chat       TEXT,
  baseline        TEXT,
  target_avatar   TEXT,
  portrait_changed INTEGER NOT NULL DEFAULT 0,
  publication_id  TEXT,
  -- Token of the whole-session save that set this revision, as on chats: a redelivery
  -- acknowledges by it, and a stale answer names it so a client builds only on its own
  -- lost save. NULL when no such save did (creates, patches, conversions).
  save_token      TEXT
);

CREATE INDEX IF NOT EXISTS idx_cocreator_sessions_modified
  ON cocreator_sessions(modified DESC);

-- One row per turn, shaped like the messages table so shared/chat/message.ts serves both.
-- No name column: a design session has exactly two speakers, so the label is UI text
-- rather than data worth storing per row.
CREATE TABLE IF NOT EXISTS cocreator_messages (
  session_id TEXT    NOT NULL REFERENCES cocreator_sessions(id) ON DELETE CASCADE,
  id         TEXT    NOT NULL,
  position   INTEGER NOT NULL,
  is_user    INTEGER NOT NULL,
  swipe_id   INTEGER NOT NULL DEFAULT 0,
  swipes     TEXT    NOT NULL,
  swipe_info TEXT    NOT NULL,
  PRIMARY KEY (session_id, id)
) WITHOUT ROWID;

CREATE UNIQUE INDEX IF NOT EXISTS idx_cocreator_messages_order
  ON cocreator_messages(session_id, position);

-- Preset Co-Creator. Its mutable workspace document is deliberately separate from the
-- immutable preset revisions: autosaving a transcript or test must never rewrite history.
CREATE TABLE IF NOT EXISTS preset_cocreator_sessions (
  id                    TEXT    PRIMARY KEY,
  title                 TEXT    NOT NULL,
  created               INTEGER NOT NULL,
  modified              INTEGER NOT NULL,
  document_revision     INTEGER NOT NULL DEFAULT 0,
  document              TEXT    NOT NULL,
  source_preset_id      TEXT,
  target_preset_id      TEXT,
  target_preset_version TEXT,
  draft_revision        INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_preset_cocreator_sessions_modified
  ON preset_cocreator_sessions(modified DESC);

CREATE TABLE IF NOT EXISTS preset_cocreator_revisions (
  session_id    TEXT    NOT NULL REFERENCES preset_cocreator_sessions(id) ON DELETE CASCADE,
  revision      INTEGER NOT NULL,
  created       INTEGER NOT NULL,
  source        TEXT    NOT NULL,
  summary       TEXT    NOT NULL,
  turn_id       TEXT,
  operation_id  TEXT    NOT NULL,
  preset        TEXT    NOT NULL,
  diff          TEXT    NOT NULL,
  restored_from INTEGER,
  PRIMARY KEY (session_id, revision),
  UNIQUE (session_id, operation_id)
) WITHOUT ROWID;

-- Document writes also carry operation ids. Keeping them separately makes retrying an
-- earlier network response idempotent even after later autosaves have landed.
CREATE TABLE IF NOT EXISTS preset_cocreator_document_operations (
  session_id   TEXT    NOT NULL REFERENCES preset_cocreator_sessions(id) ON DELETE CASCADE,
  operation_id TEXT    NOT NULL,
  revision     INTEGER NOT NULL,
  PRIMARY KEY (session_id, operation_id)
) WITHOUT ROWID;

-- A publication bridges SQLite and one portable JSON file. The operation id plus recorded
-- content version lets an interrupted request prove that its file write already landed.
CREATE TABLE IF NOT EXISTS preset_cocreator_publications (
  session_id    TEXT    NOT NULL REFERENCES preset_cocreator_sessions(id) ON DELETE CASCADE,
  operation_id  TEXT    NOT NULL,
  created       INTEGER NOT NULL,
  revision      INTEGER NOT NULL,
  preset_id     TEXT    NOT NULL,
  preset_version TEXT   NOT NULL,
  created_file  INTEGER NOT NULL,
  PRIMARY KEY (session_id, operation_id)
) WITHOUT ROWID;

-- Written before crossing the SQLite/file boundary. If the process stops after replacing
-- a preset but before recording the publication, the same operation id can prove that a
-- matching file is this operation's interrupted result rather than a pre-existing name.
CREATE TABLE IF NOT EXISTS preset_cocreator_publication_attempts (
  session_id   TEXT    NOT NULL REFERENCES preset_cocreator_sessions(id) ON DELETE CASCADE,
  operation_id TEXT    NOT NULL,
  created      INTEGER NOT NULL,
  revision     INTEGER NOT NULL,
  preset_id    TEXT    NOT NULL,
  PRIMARY KEY (session_id, operation_id)
) WITHOUT ROWID;

-- Model Arena: one row per completed blind round.
--
-- Both sides live in one row rather than two, because a round is the unit of evidence:
-- half a comparison says nothing, and a schema that can store one is a schema that will.
-- Written once and never updated, so there is no revision column — an abandoned round is
-- never recorded at all.
--
-- Deliberately NOT derived into a ratings table. The leaderboard replays these rows in
-- order, which is what makes a rating impossible to drift from the rounds behind it and
-- lets the K-factor change without invalidating history. Same rule as Stats.
CREATE TABLE IF NOT EXISTS arena_rounds (
  id             TEXT    PRIMARY KEY,
  created        INTEGER NOT NULL,
  -- The card PNG filename. Not a foreign key: a deleted card must not take its rounds
  -- with it, the way a deleted character keeps its Stats history.
  character_id   TEXT    NOT NULL,
  probe          TEXT    NOT NULL,
  -- Contender pool ids resolve against settings for a name; the model and provider are
  -- facts about what actually ran and are what an unresolvable id falls back to.
  left_id        TEXT    NOT NULL,
  left_model     TEXT    NOT NULL,
  left_provider  TEXT    NOT NULL,
  left_text      TEXT    NOT NULL,
  right_id       TEXT    NOT NULL,
  right_model    TEXT    NOT NULL,
  right_provider TEXT    NOT NULL,
  right_text     TEXT    NOT NULL,
  -- left | right | tie | bad. Never null.
  verdict        TEXT    NOT NULL
);

-- Ascending, because chronological replay is the only read the leaderboard makes.
CREATE INDEX IF NOT EXISTS idx_arena_rounds_created ON arena_rounds(created ASC);

-- What each side of a blind round used: the connection it ran on (for its prices), its
-- token counts and how long it took. Recorded from 3.0 on (schema 15); older rounds have no
-- rows, and nothing estimates them. A table of its own because CREATE TABLE IF NOT EXISTS
-- never adds a column to an arena_rounds a library already has. Deleted with its round.
CREATE TABLE IF NOT EXISTS arena_round_usage (
  round_id          TEXT    NOT NULL REFERENCES arena_rounds(id) ON DELETE CASCADE,
  -- left | right
  side              TEXT    NOT NULL,
  connection_id     TEXT    NOT NULL,
  prompt_tokens     INTEGER,
  completion_tokens INTEGER,
  ms                INTEGER,
  first_token_ms    INTEGER,
  PRIMARY KEY (round_id, side)
);

-- Model Arena tournaments: the bracket definition.
--
-- This row is the *plan*, and it is the one Arena thing that may be edited — a name and
-- an active/abandoned flag, that is all. Who advanced to a later stage is not stored:
-- it is derived by replaying arena_matches, the same way a rating is derived from the
-- rounds, so a bracket position cannot drift from the match that earned it. Completion
-- is derived too (the final has a match), which is why status has no 'completed'.
CREATE TABLE IF NOT EXISTS arena_tournaments (
  id       TEXT    PRIMARY KEY,
  created  INTEGER NOT NULL,
  name     TEXT    NOT NULL,
  -- active | abandoned. Abandoning freezes the bracket; the matches already played stay
  -- on the career ladder, because evidence you can un-see was never evidence.
  status   TEXT    NOT NULL,
  -- 4 | 8 | 16. Powers of two only, so the bracket is balanced and no bye is invented.
  size     INTEGER NOT NULL,
  -- JSON arrays: the entrant ids in bracket-slot order, and the per-stage {characterId,
  -- cue} plan. Read defensively; a hand-edited row must not invent a stage or an entrant.
  entrants TEXT    NOT NULL,
  stages   TEXT    NOT NULL
);

-- One row per completed elimination match. Write-once, exactly like arena_rounds, and for
-- the same reason: a match is evidence, and evidence you can edit is not evidence.
--
-- verdict is only ever left or right. A dead heat is re-rolled once and then judged, so
-- tie/bad are consumed by that flow and never become advancement evidence; the rerolled
-- flag records that the match needed the second roll.
CREATE TABLE IF NOT EXISTS arena_matches (
  id             TEXT    PRIMARY KEY,
  tournament_id  TEXT    NOT NULL REFERENCES arena_tournaments(id) ON DELETE CASCADE,
  created        INTEGER NOT NULL,
  stage          INTEGER NOT NULL,
  match_index    INTEGER NOT NULL,
  -- Denormalised from the stage plan, like a round's character_id/cue: the plan can be
  -- edited away and a deleted card must not take its matches with it.
  character_id   TEXT    NOT NULL,
  cue            TEXT    NOT NULL,
  left_id        TEXT    NOT NULL,
  left_model     TEXT    NOT NULL,
  left_provider  TEXT    NOT NULL,
  left_text      TEXT    NOT NULL,
  right_id       TEXT    NOT NULL,
  right_model    TEXT    NOT NULL,
  right_provider TEXT    NOT NULL,
  right_text     TEXT    NOT NULL,
  verdict        TEXT    NOT NULL,
  rerolled       INTEGER NOT NULL DEFAULT 0
);

-- One match per bracket slot. The unique index is what makes a double-submit a rejected
-- write rather than a second match nobody can place.
CREATE UNIQUE INDEX IF NOT EXISTS idx_arena_matches_slot
  ON arena_matches(tournament_id, stage, match_index);
`;

export function createSchema(database: Database): void {
  // Checked before anything is written: stamping the current version onto an older schema
  // would claim columns that table does not have.
  const existing = schemaVersionOf(database);
  if (existing !== null && existing < MIN_SCHEMA_VERSION) throw new LibraryTooOldError();

  database.exec(SCHEMA);
  database
    .query('INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)')
    .run('schema_version', String(SCHEMA_VERSION));
}

export function openDatabase(path: string): Database {
  const database = new Database(path, { create: true });

  // foreign_keys is a per-CONNECTION setting, not a property of the file. Without it
  // here, ON DELETE CASCADE silently does nothing and orphaned message rows accumulate
  // invisibly.
  database.exec('PRAGMA foreign_keys = ON');

  /*
   * WAL is faster, but it spreads the database across chats.db, -wal and -shm — and the one
   * thing every sync client gets wrong is treating three interdependent files as three
   * independent ones, uploading them at different moments. In a synced folder that is
   * corruption waiting to happen, so trade write throughput for a single self-contained
   * file. journal_mode is persisted in the file header, so a library moved back off a synced
   * folder picks WAL up again on the next open.
   */
  const synced = detectCloudProvider(path) !== null;
  database.exec(`PRAGMA journal_mode = ${synced ? 'DELETE' : 'WAL'}`);
  // NORMAL is crash-safe only with WAL. With a rollback journal, SQLite documents a small
  // chance that a power cut at the wrong moment corrupts the file, so the synced case pays
  // for the extra sync — chat saves are debounced, so it is a handful per minute at most.
  database.exec(`PRAGMA synchronous = ${synced ? 'FULL' : 'NORMAL'}`);
  /*
   * Wait briefly for a lock instead of failing at once. Another process may read this file —
   * TokenTrail opens it for history — and without WAL its read lock blocks our commit, which
   * with SQLite's default of no timeout fails a chat save outright with "database is locked".
   * Kept short because bun:sqlite is synchronous: a wait here holds up the whole server.
   */
  database.exec('PRAGMA busy_timeout = 2000');

  try {
    createSchema(database);
  } catch (error) {
    database.close();
    throw error;
  }
  return database;
}

let instance: Database | null = null;
/** Where `instance` was opened. Remembered so a close still finds it after PATHS moves. */
let instancePath: string | null = null;

/** The application database, opened on first use. */
export function getDb(): Database {
  if (!instance) {
    instancePath = PATHS.db;
    instance = openDatabase(instancePath);
  }
  return instance;
}

/** Fold the write-ahead log into the main file and switch it off, leaving one file. */
function settle(database: Database): void {
  // TRUNCATE rather than PASSIVE (which can leave frames behind) or FULL (which does not
  // shrink the log). This is the step that matters: in WAL mode most of the database can be
  // sitting in chats.db-wal, so moving chats.db alone without it loses nearly everything.
  database.exec('PRAGMA wal_checkpoint(TRUNCATE)');
  // Bun caches prepared statements, so close() does not release the connection the way a
  // plain sqlite3_close would, and SQLite never gets round to deleting the sidecars itself.
  // Leaving WAL removes chats.db-wal explicitly — the one that carries data.
  database.exec('PRAGMA journal_mode = DELETE');
}

/**
 * Put the database at rest so its file can be moved as a single self-contained unit.
 *
 * Handles the case where nothing has opened it in this process but a previous run left a log
 * behind: that log holds real data, so it is folded in rather than treated as an obstacle.
 */
export function closeDatabase(): void {
  const path = instancePath ?? PATHS.db;
  let settled = false;

  if (instance) {
    try {
      settle(instance);
      settled = true;
    } catch {
      // Releasing the handle still matters more than settling cleanly. The sidecars stay
      // where they are, and the caller refuses to move a database that still has them.
    }
    instance.close();
    instance = null;
    instancePath = null;
  } else if (existsSync(`${path}-wal`)) {
    /*
     * A log left by a run that did not shut down cleanly, or by another process holding the
     * database right now. Folding it in is worth attempting, because the data in it is real —
     * but failing is not worth throwing over: nothing is moved until the caller has checked
     * that the sidecars are gone.
     */
    try {
      const recovered = new Database(path, { readwrite: true });
      try {
        settle(recovered);
        settled = true;
      } finally {
        recovered.close();
      }
    } catch {
      return;
    }
  } else {
    settled = true;
  }

  /*
   * Only once settle succeeded. chats.db-wal holds real data until it has been checkpointed,
   * so deleting it on the failure path would be the exact data loss this function exists to
   * prevent. -shm is pure scratch and is rebuilt on demand.
   */
  if (!settled) return;

  for (const suffix of ['-wal', '-shm']) {
    try {
      unlinkSync(`${path}${suffix}`);
    } catch {
      // Already gone, which is the expected case.
    }
  }
}
