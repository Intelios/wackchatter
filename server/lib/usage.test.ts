import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { USAGE_DIR_NAME, USAGE_LOG_MAX_BYTES, type UsageRecord } from '../../shared/types/usage.ts';
import { appendUsage, libraryPointerPath, publishLibraryPointer, usageLogPath } from './usage.ts';

let home: string;
// bun test runs the whole suite in one process, so a test that sets WC_DATA_DIR has to put
// it back — the same reason location.test.ts captures it at module load.
const originalDataDir = process.env.WC_DATA_DIR;

beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), 'wc-usage-'));
  delete process.env.WC_DATA_DIR;
});

afterEach(() => {
  rmSync(home, { recursive: true, force: true });
  if (originalDataDir === undefined) delete process.env.WC_DATA_DIR;
  else process.env.WC_DATA_DIR = originalDataDir;
});

function record(overrides: Partial<UsageRecord> = {}): UsageRecord {
  return {
    v: 2,
    library_id: 'test-library',
    outcome: 'completed',
    id: 'gen-1',
    ts: '2026-08-31T10:00:05.000Z',
    feature: 'chat',
    session_id: 'chat-a',
    provider: 'openrouter',
    model: 'anthropic/claude-sonnet-5',
    input_tokens: 8421,
    output_tokens: 612,
    reasoning_tokens: 0,
    cache_read_tokens: 0,
    cache_write_tokens: 0,
    duration_ms: 9210,
    estimated: false,
    aborted: false,
    ...overrides,
  };
}

function lines(): string[] {
  return readFileSync(usageLogPath(home), 'utf8').split('\n').filter(Boolean);
}

describe('appendUsage', () => {
  test('creates the directory and appends one line per record', () => {
    expect(appendUsage(record(), home)).toBe(true);
    expect(appendUsage(record({ id: 'gen-2' }), home)).toBe(true);

    const written = lines();
    expect(written).toHaveLength(2);
    expect(JSON.parse(written[0]!)).toEqual(record());
    expect(JSON.parse(written[1]!).id).toBe('gen-2');
  });

  test('each line is self-contained JSON, so a reader can tail it', () => {
    appendUsage(record(), home);
    const raw = readFileSync(usageLogPath(home), 'utf8');
    // Trailing newline matters: a reader that stops at the last \n must not be left
    // holding a complete record it decided was partial.
    expect(raw.endsWith('\n')).toBe(true);
    expect(raw.includes('\n')).toBe(true);
    expect(raw.trimEnd().includes('\n')).toBe(false);
  });

  test('the log is owner-readable only — it names models and characters', () => {
    appendUsage(record(), home);
    expect(statSync(usageLogPath(home)).mode & 0o777).toBe(0o600);
  });

  test('retains the ledger after the old size cap', () => {
    const path = usageLogPath(home);
    appendUsage(record(), home);
    writeFileSync(path, 'x'.repeat(USAGE_LOG_MAX_BYTES + 1));

    appendUsage(record({ id: 'after-rotation' }), home);

    expect(existsSync(`${path}.1`)).toBe(false);
    expect(readFileSync(path, 'utf8')).toContain('after-rotation');
    expect(statSync(path).size).toBeGreaterThan(USAGE_LOG_MAX_BYTES);
  });

  test('a log below the cap is left alone', () => {
    appendUsage(record(), home);
    appendUsage(record({ id: 'gen-2' }), home);
    expect(existsSync(`${usageLogPath(home)}.1`)).toBe(false);
  });

  test('reports failure rather than throwing when the path is unusable', () => {
    // A file where the directory has to go: mkdir cannot succeed, and a generation must
    // not be taken down by it.
    writeFileSync(join(home, '.wackchatter'), 'not a directory');
    expect(appendUsage(record(), home)).toBe(false);
  });
});

describe('publishLibraryPointer', () => {
  test('writes a versioned pointer at the fixed path', () => {
    publishLibraryPointer(home);

    const pointer = JSON.parse(readFileSync(libraryPointerPath(home), 'utf8'));
    expect(pointer.version).toBe(1);
    expect(typeof pointer.dataDir).toBe('string');
    expect(pointer.dataDir.length).toBeGreaterThan(0);
    expect(Number.isNaN(Date.parse(pointer.updated))).toBe(false);
  });

  test('is idempotent — a second boot overwrites rather than appending', () => {
    publishLibraryPointer(home);
    publishLibraryPointer(home);
    expect(JSON.parse(readFileSync(libraryPointerPath(home), 'utf8')).version).toBe(1);
  });

  test('a WC_DATA_DIR boot leaves an existing pointer untouched', () => {
    // Written by hand, naming the real library: the assertion must not depend on where
    // PATHS happens to point, and the file stands in for the user's published pointer.
    mkdirSync(join(home, USAGE_DIR_NAME));
    const path = libraryPointerPath(home);
    const contents =
      '{"version":1,"dataDir":"/the/real/library","updated":"2026-09-22T00:00:00.000Z"}\n';
    writeFileSync(path, contents);

    process.env.WC_DATA_DIR = join(home, 'scratch');
    publishLibraryPointer(home);

    expect(readFileSync(path, 'utf8')).toBe(contents);
  });

  test('a WC_DATA_DIR boot does not create a pointer either', () => {
    // The override is not the library's published location, and the boot has nothing to
    // say about where that is — silence, not a pointer at the scratch copy.
    process.env.WC_DATA_DIR = join(home, 'scratch');
    publishLibraryPointer(home);
    expect(existsSync(libraryPointerPath(home))).toBe(false);
  });

  test('the next ordinary boot publishes again', () => {
    const path = libraryPointerPath(home);
    process.env.WC_DATA_DIR = join(home, 'scratch');
    publishLibraryPointer(home);
    expect(existsSync(path)).toBe(false);

    delete process.env.WC_DATA_DIR;
    publishLibraryPointer(home);
    expect(JSON.parse(readFileSync(path, 'utf8')).version).toBe(1);
  });
});

// Discovery must follow relocation without publishing scratch test libraries.
describe('runtime discovery', () => {
  test('uses the actual server addresses and does not overwrite the persistent pointer', async () => {
    const { configureRuntime, runtimeDescriptor, libraryIdentity } = await import('./usage.ts');
    configureRuntime('http://localhost:9898', 'http://localhost:5173', home);
    const runtime = JSON.parse(readFileSync(join(home, '.wackchatter/runtime.json'), 'utf8'));
    expect(runtime).toEqual(runtimeDescriptor());
    expect(runtime.libraryId).toBe(libraryIdentity());
    expect(runtime.apiUrl).toBe('http://localhost:9898');
    expect(existsSync(libraryPointerPath(home))).toBe(false);
    process.env.WC_DATA_DIR = 'scratch';
    configureRuntime('http://localhost:9999', 'http://localhost:9999', home);
    expect(JSON.parse(readFileSync(join(home, '.wackchatter/runtime.json'), 'utf8')).apiUrl).toBe(
      'http://localhost:9898',
    );
  });
});
