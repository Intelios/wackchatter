import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DEFAULT_DATA_DIR, PATHS, setDataDir } from './paths.ts';
import { describeKeys, getApiKey, pruneApiKeys, setApiKey } from './secrets.ts';

/* See the note in paths.test.ts: setDataDir is process-wide state and must be put back. */
let dir: string;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'wc-secrets-'));
  setDataDir(dir);
});

afterEach(() => {
  setDataDir(DEFAULT_DATA_DIR);
  rmSync(dir, { recursive: true, force: true });
});

describe('secrets store', () => {
  test('keeps each connection key apart and reports only a hint', () => {
    setApiKey('a', '  sk-alpha-1234  ');
    setApiKey('b', 'sk-beta-5678');

    expect(getApiKey('a')).toBe('sk-alpha-1234');
    expect(getApiKey('b')).toBe('sk-beta-5678');
    expect(describeKeys(['a', 'b', 'c'])).toEqual({
      a: { present: true, hint: '1234' },
      b: { present: true, hint: '5678' },
      c: { present: false, hint: '' },
    });
  });

  test('clearing one key leaves the others', () => {
    setApiKey('a', 'sk-alpha');
    setApiKey('b', 'sk-beta');
    setApiKey('a', null);

    expect(getApiKey('a')).toBeNull();
    expect(getApiKey('b')).toBe('sk-beta');
  });

  test('pruning drops only keys whose connection is gone', () => {
    setApiKey('a', 'sk-alpha');
    setApiKey('b', 'sk-beta');
    pruneApiKeys(['b']);

    expect(JSON.parse(readFileSync(PATHS.secrets, 'utf8'))).toEqual({ b: 'sk-beta' });
  });

  // Replaced through a temporary sibling and a rename, like every other library file, so
  // a crash mid-write can never leave truncated JSON that reads back as "no keys".
  test('writes atomically and leaves no temporary file behind', () => {
    setApiKey('a', 'sk-alpha');
    setApiKey('b', 'sk-beta');

    expect(readdirSync(dir).filter((name) => name.startsWith('secrets.json'))).toEqual([
      'secrets.json',
    ]);
  });

  test.skipIf(process.platform === 'win32')('is readable by its owner only', () => {
    // An existing file with a wide mode is narrowed on the next write, not trusted.
    writeFileSync(PATHS.secrets, '{}', { mode: 0o644 });
    setApiKey('a', 'sk-alpha');

    expect(statSync(PATHS.secrets).mode & 0o777).toBe(0o600);
  });
});
