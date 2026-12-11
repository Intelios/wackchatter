import type { Database } from 'bun:sqlite';
import { afterEach, describe, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { openDatabase } from './db.ts';

const opened: Database[] = [];
const dirs: string[] = [];

function open(...segments: string[]): Database {
  const dir = mkdtempSync(join(tmpdir(), 'wc-db-'));
  dirs.push(dir);
  const folder = join(dir, ...segments);
  mkdirSync(folder, { recursive: true });
  const database = openDatabase(join(folder, 'chats.db'));
  opened.push(database);
  return database;
}

function pragma(database: Database, name: string): unknown {
  const row = database.query(`PRAGMA ${name}`).get() as Record<string, unknown>;
  return Object.values(row)[0];
}

afterEach(() => {
  for (const database of opened.splice(0)) database.close();
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true });
});

describe('openDatabase', () => {
  test('a local library uses the write-ahead log', () => {
    const database = open('library');
    expect(pragma(database, 'journal_mode')).toBe('wal');
    // NORMAL: crash-safe under WAL.
    expect(pragma(database, 'synchronous')).toBe(1);
    expect(pragma(database, 'foreign_keys')).toBe(1);
  });

  // One self-contained file for the sync client, and with a rollback journal NORMAL is no
  // longer crash-safe, so it syncs fully.
  test('a synced library keeps one file and syncs fully', () => {
    const database = open('Dropbox', 'library');
    expect(pragma(database, 'journal_mode')).toBe('delete');
    expect(pragma(database, 'synchronous')).toBe(2);
  });

  // SQLite's default is no wait at all: another reader's lock fails a save outright.
  test('waits briefly for a lock rather than failing at once', () => {
    expect(pragma(open('library'), 'busy_timeout')).toBe(2000);
  });
});
