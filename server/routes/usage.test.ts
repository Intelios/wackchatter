import { afterEach, beforeEach, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { PATHS, setDataDir } from '../lib/paths.ts';
import { resetSettingsCache } from '../lib/settings.ts';
import { usageLogPath } from '../lib/usage.ts';
import { handleUsageRoute } from './usage.ts';

let home: string;
let originalDir: string;

beforeEach(() => {
  originalDir = PATHS.root;
  home = mkdtempSync(join(tmpdir(), 'wc-usage-route-'));
  const library = join(home, 'library');
  mkdirSync(library);
  setDataDir(library);
  resetSettingsCache();
  writeFileSync(
    PATHS.settings,
    JSON.stringify({
      usageLog: true,
      connections: [
        {
          id: 'or',
          name: 'OpenRouter',
          provider: 'openrouter',
          baseUrl: 'https://openrouter.ai/api/v1',
        },
      ],
    }),
  );
});

afterEach(() => {
  setDataDir(originalDir);
  resetSettingsCache();
  rmSync(home, { recursive: true, force: true });
});

test('the usage route persists cache reads and writes in the existing v2 columns', async () => {
  const response = await handleUsageRoute(
    new Request('http://localhost/api/usage', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({
        id: 'generation-1',
        ts: new Date().toISOString(),
        feature: 'presetCocreator',
        sessionId: 'preset-session',
        connectionId: 'or',
        model: 'anthropic/claude-opus-5.5',
        inputTokens: 3000,
        outputTokens: 100,
        reasoningTokens: 20,
        cacheReadTokens: 6000,
        cacheWriteTokens: 1000,
        durationMs: 500,
        estimated: false,
        outcome: 'completed',
        aborted: false,
      }),
    }),
    [],
    home,
  );

  expect(response?.status).toBe(200);
  const lines = readFileSync(usageLogPath(home), 'utf8').trim().split('\n');
  expect(lines).toHaveLength(1);
  expect(JSON.parse(lines[0]!)).toMatchObject({
    v: 2,
    id: 'generation-1',
    provider: 'openrouter',
    input_tokens: 3000,
    cache_read_tokens: 6000,
    cache_write_tokens: 1000,
  });
});

test('a provider-billed cost is kept, and a junk one is dropped', async () => {
  const post = (id: string, costUsd: unknown) =>
    handleUsageRoute(
      new Request('http://localhost/api/usage', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          id,
          ts: new Date().toISOString(),
          feature: 'chat',
          connectionId: 'or',
          model: 'anthropic/claude-haiku-5.5',
          inputTokens: 10,
          outputTokens: 2,
          reasoningTokens: 0,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
          costUsd,
          durationMs: 5,
          estimated: false,
          outcome: 'completed',
          aborted: false,
        }),
      }),
      [],
      home,
    );
  await post('billed', 0.0042);
  await post('junk', 'lots');
  const [billed, junk] = readFileSync(usageLogPath(home), 'utf8')
    .trim()
    .split('\n')
    .map((line) => JSON.parse(line));
  expect(billed.cost_usd).toBe(0.0042);
  expect(Object.hasOwn(junk, 'cost_usd')).toBe(false);
});
