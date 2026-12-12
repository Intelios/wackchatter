/**
 * WackChatter server.
 *
 * Deliberately thin: files, database and a streaming proxy. Prompt assembly happens in
 * the browser (see shared/prompt), so the server never needs to know what a preset means.
 *
 * Dev:  vite on 5173 proxies /api here.
 * Prod: this process serves dist/ and /api on one port.
 */

import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { chatStore } from './lib/chats.ts';
import { errorResponse, handle, notFound } from './lib/http.ts';
import { LIBRARY_TOO_OLD_MESSAGE, libraryTooOld } from './lib/libraryVersion.ts';
import { initDataLocation } from './lib/location.ts';
import { ensureDataDirs, PATHS, PROJECT_ROOT } from './lib/paths.ts';
import { ensureDefaultPreset } from './lib/presets.ts';
import { degradedReason, isSwitching, refuseLibrary } from './lib/relocate.ts';
import { configureRuntime, publishLibraryPointer } from './lib/usage.ts';
import { handleArenaRoute } from './routes/arena.ts';
import { handleBackgroundRoute } from './routes/backgrounds.ts';
import { handleBackupRoute } from './routes/backups.ts';
import { handleCharacterRoute } from './routes/characters.ts';
import { handleChatRoute } from './routes/chats.ts';
import { handleCocreatorRoute } from './routes/cocreator.ts';
import { handleGenerateRoute } from './routes/generate.ts';
import { handleIntegrationRoute } from './routes/integration.ts';
import { handleLibraryRoute } from './routes/library.ts';
import { handleLocationRoute } from './routes/location.ts';
import { handleLorebookRoute } from './routes/lorebooks.ts';
import { handlePersonaRoute } from './routes/personas.ts';
import { handlePresetCocreatorRoute } from './routes/preset-cocreator.ts';
import { handlePresetRoute } from './routes/presets.ts';
import { handleReferencePresetRoute } from './routes/referencePresets.ts';
import { handleSettingsRoute } from './routes/settings.ts';
import { handleShutdownRoute } from './routes/shutdown.ts';
import { handleUsageRoute } from './routes/usage.ts';
import { handleVersionRoute } from './routes/version.ts';

const PORT = Number(process.env.WC_PORT ?? 8787);
const IS_PROD = process.env.NODE_ENV === 'production';
const DIST_DIR = join(PROJECT_ROOT, 'dist');

const LOOPBACK_HOSTS = new Set(['localhost', '127.0.0.1', '::1']);

/**
 * Reject requests whose Host or Origin header points somewhere other than loopback.
 * Binding to 127.0.0.1 is the real guard; this is defence in depth against DNS
 * rebinding and browser-based cross-site requests that reach us over loopback.
 */
function forbiddenOrigin(request: Request): boolean {
  const host = request.headers.get('host');
  if (host && !LOOPBACK_HOSTS.has(host.replace(/:\d+$/, ''))) return true;

  const origin = request.headers.get('origin');
  if (!origin) return false;
  try {
    return !LOOPBACK_HOSTS.has(new URL(origin).hostname);
  } catch {
    return true;
  }
}

// Must come first: this decides which directory everything below reads and writes.
const dataLocation = initDataLocation();
if (libraryTooOld(PATHS.root)) {
  // Nothing is created, converted or published: the library stays exactly as it was, and
  // every request answers with what to do about it.
  console.error(`[wackchatter] ${LIBRARY_TOO_OLD_MESSAGE} (${PATHS.root})`);
  refuseLibrary(LIBRARY_TOO_OLD_MESSAGE);
} else {
  ensureDataDirs();
  await ensureDefaultPreset();
  // Opens the database and converts a 2.3 library before the first request is served.
  chatStore();
  // Says where the library is, for anything accounting for what it cost. Written whether or
  // not the usage log is on — but never under WC_DATA_DIR, which is an override for this
  // process, not the library's published location — see publishLibraryPointer.
  publishLibraryPointer();
}

type RouteHandler = (request: Request, segments: string[]) => Promise<Response | null>;

const API_ROUTES: Record<string, RouteHandler> = {
  arena: handleArenaRoute,
  backgrounds: handleBackgroundRoute,
  backups: handleBackupRoute,
  characters: handleCharacterRoute,
  cocreator: handleCocreatorRoute,
  'preset-cocreator': handlePresetCocreatorRoute,
  presets: handlePresetRoute,
  'reference-presets': handleReferencePresetRoute,
  library: handleLibraryRoute,
  location: handleLocationRoute,
  lorebooks: handleLorebookRoute,
  personas: handlePersonaRoute,
  chats: handleChatRoute,
  generate: handleGenerateRoute,
  settings: handleSettingsRoute,
  shutdown: handleShutdownRoute,
  integration: handleIntegrationRoute,
  usage: handleUsageRoute,
  version: handleVersionRoute,
};

async function serveApi(request: Request, url: URL): Promise<Response> {
  const parts = url.pathname
    .replace(/^\/api\/?/, '')
    .split('/')
    .filter(Boolean);
  const [group, ...segments] = parts;

  if (!group) return notFound('No API route specified.');

  /*
   * While the data folder is moving, every route but the one the panel polls is refused.
   * Half of them would read the old root and half the new one, and a concurrent POST to
   * /api/location hits this too — which makes the switch single-flight without a lock.
   *
   * Static assets are deliberately not gated: the browser has to be able to reload the app.
   * Shutdown is deliberately not gated: killing a stuck server is exactly what you want.
   */
  if (group !== 'shutdown') {
    const restart = degradedReason();
    if (restart) return errorResponse(restart, 503);
    if (isSwitching() && !(group === 'location' && request.method === 'GET')) {
      return errorResponse('Moving your data folder — try again in a moment.', 503);
    }
  }

  const route = API_ROUTES[group];
  if (!route) return notFound(`Unknown API route "/${group}".`);

  const response = await route(request, segments);
  return response ?? notFound(`No handler for ${request.method} ${url.pathname}.`);
}

/** Serve the built frontend, falling back to index.html so client routing works. */
async function serveStatic(url: URL): Promise<Response> {
  if (!IS_PROD) {
    return new Response(
      'WackChatter API is running.\n\nStart the frontend with `bun run dev:client` ' +
        'and open http://localhost:5173\n',
      { headers: { 'content-type': 'text/plain' } },
    );
  }

  const requested = join(DIST_DIR, url.pathname);
  if (url.pathname !== '/' && existsSync(requested)) {
    // Vite puts a content hash in every filename under /assets, so these are safe to keep
    // forever: a changed file is a changed URL. Anything else gets revalidated.
    const immutable = url.pathname.startsWith('/assets/');
    return new Response(Bun.file(requested), {
      headers: {
        'cache-control': immutable ? 'public, max-age=31536000, immutable' : 'no-cache',
      },
    });
  }

  const index = join(DIST_DIR, 'index.html');
  if (!existsSync(index)) {
    return new Response('Frontend not built. Run `bun run build`.', { status: 503 });
  }
  /*
   * Never cached, and this is load-bearing rather than tidy.
   *
   * index.html is the only unhashed file, and it is what names the hashed bundles. Served
   * with no cache-control and no validator, it falls to Chrome's heuristic caching — so a
   * rebuild lands on disk, the server restarts, and the browser still runs the previous
   * build out of its own cache, bundles and all, with nothing to revalidate against. The
   * app looks unchanged and the rebuild looks broken.
   */
  return new Response(Bun.file(index), {
    headers: { 'content-type': 'text/html', 'cache-control': 'no-cache' },
  });
}

function startServer() {
  try {
    return Bun.serve({
      // Loopback only. The API is unauthenticated, so it must never be reachable from
      // other hosts. Remote access would need explicit opt-in plus authentication.
      hostname: '127.0.0.1',
      port: PORT,
      // Generation can be slow; the default 10s idle timeout would cut streams off.
      idleTimeout: 255,
      fetch(request, server) {
        const url = new URL(request.url);
        // 255s is Bun's ceiling, and a reply asked for whole sends the browser nothing
        // until the model has finished thinking, which can take longer. A closed tab still
        // aborts at once; the upstream call keeps its own idle limit.
        if (url.pathname === '/api/generate') server.timeout(request, 0);
        return handle(() => {
          if (url.pathname.startsWith('/api')) {
            if (forbiddenOrigin(request)) {
              return errorResponse('Cross-origin requests are not allowed.', 403);
            }
            return serveApi(request, url);
          }
          return serveStatic(url);
        });
      },
    });
  } catch (error) {
    /*
     * Overwhelmingly this is a second copy of WackChatter, and the launcher hands the
     * user a stack trace unless we say so. Worth catching by name: the two fixes are
     * different, and neither is guessable from "Failed to start server".
     */
    if ((error as { code?: string }).code !== 'EADDRINUSE') throw error;
    console.error(`\n  Port ${PORT} is already in use.\n`);
    console.error(`  WackChatter may already be running — check http://localhost:${PORT}`);
    console.error(`  Otherwise start this copy elsewhere:  WC_PORT=${PORT + 1} ./start.sh\n`);
    process.exit(1);
  }
}

const server = startServer();

const appUrl = IS_PROD ? `http://localhost:${server.port}` : 'http://localhost:5173';
configureRuntime(`http://localhost:${server.port}`, appUrl);
const dataNote =
  dataLocation.source === 'env'
    ? ' (WC_DATA_DIR)'
    : dataLocation.source === 'pointer'
      ? ' (custom)'
      : '';

console.log(`  WackChatter API   http://localhost:${server.port}`);
console.log(`  App               ${appUrl}`);
console.log(`  Data              ${PATHS.root}${dataNote}`);

if (IS_PROD && process.env.WC_NO_OPEN !== '1') {
  const opener =
    process.platform === 'darwin' ? 'open' : process.platform === 'win32' ? 'start' : 'xdg-open';
  Bun.spawn([opener, appUrl], { stdout: 'ignore', stderr: 'ignore' });
}
