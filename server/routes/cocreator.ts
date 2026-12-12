/**
 * Character Co-Creator session CRUD + the session's working avatar.
 *
 * There is deliberately no `POST /:id/finish`. Finish is a client sequence over the existing
 * character endpoints — create the card, patch the stashed fields onto it, then record which
 * card the session produced. Putting the stash-to-card mapping here would move card assembly
 * into a server that otherwise never builds one.
 */

import { existsSync, unlinkSync } from 'node:fs';
import type { ChatMessage, StaleChatRevision } from '../../shared/types/chat.ts';
import type {
  CardStash,
  CocreatorCardBaseline,
  CocreatorPublication,
  CocreatorSideChat,
  ExampleSelection,
  SessionModelSettings,
} from '../../shared/types/cocreator.ts';
import {
  CharacterConflictError,
  getCharacterImage,
  getCharacterRecord,
} from '../lib/characters.ts';
import { type CocreatorSaveResult, cocreatorStore } from '../lib/cocreator.ts';
import { atomicWrite } from '../lib/fs.ts';
import { errorResponse, json, notFound, readJson } from '../lib/http.ts';
import { PATHS, safeJoin } from '../lib/paths.ts';
import { portraitResponse } from '../lib/portraits.ts';

interface ReplaceBody {
  compaction?: import('../../shared/cocreator/compaction.ts').CompactionState;
  sideChat?: CocreatorSideChat | null;
  revision?: number;
  /** The revision this save replaces: compare-and-swap. */
  baseRevision?: number;
  /** Idempotency token, recorded with the revision and named in a stale answer. */
  saveId?: string;
  title?: string;
  stash?: CardStash;
  examples?: ExampleSelection;
  settings?: SessionModelSettings;
  /** Three-state like the patch body: absent keeps the recording, null clears it. */
  finishedAvatar?: string | null;
  messages?: ChatMessage[];
  baseline?: CocreatorCardBaseline | null;
  publication?: CocreatorPublication | null;
}

interface PatchBody {
  revision?: number;
  title?: string;
  stash?: CardStash;
  examples?: ExampleSelection;
  settings?: SessionModelSettings;
  avatar?: string | null;
  finishedAvatar?: string | null;
}

function saveResponse(result: CocreatorSaveResult): Response {
  if (result.kind === 'saved') return json(result.session);
  if (result.kind === 'notFound') return notFound('Session not found.');
  const conflict: StaleChatRevision = result.conflict;
  // The same body shape as a chat conflict, so `staleRevisionFrom` works unchanged.
  return json({ error: 'Session changed elsewhere.', ...conflict }, { status: 409 });
}

function badRevision(revision: unknown): boolean {
  return typeof revision !== 'number' || !Number.isSafeInteger(revision) || revision < 0;
}

/** One file per session, named by its id, so a forged id cannot escape the directory. */
function sessionAvatarPath(id: string): string | null {
  return safeJoin(PATHS.cocreatorAvatars, `${id}.png`);
}

export async function handleCocreatorRoute(
  request: Request,
  segments: string[],
): Promise<Response | null> {
  const method = request.method;
  const store = cocreatorStore();

  // /api/cocreator
  if (segments.length === 0) {
    if (method === 'GET') return json(store.listSessions());
    if (method === 'POST') {
      const body = await readJson<{
        title?: string;
        seedAvatar?: string | null;
        stash?: CardStash;
        sourceVersion?: string;
      }>(request);
      if (!body) return errorResponse('Request body is not valid JSON.');
      if (body.seedAvatar && (!body.stash || !body.sourceVersion))
        return errorResponse('The starting card fields and version are required.');
      // Write-once facts about a session's origin: both are only meaningful at creation, so
      // they ride the create call and nothing else can ever change them.
      const id = crypto.randomUUID();
      const source = body?.seedAvatar ? getCharacterRecord(body.seedAvatar) : null;
      if (body?.seedAvatar && !source) return notFound('Character not found.');
      if (body?.sourceVersion && source?.version !== body.sourceVersion)
        return json(
          {
            error: 'The character changed. Select it again to load the latest card.',
            code: 'character_conflict',
          },
          { status: 409 },
        );
      const path = sessionAvatarPath(id)!;
      try {
        const image = source ? getCharacterImage(source.detail.avatar) : null;
        if (source && !image) return notFound('Character portrait not found.');
        if (image) await atomicWrite(path, image);
        if (source && getCharacterRecord(source.detail.avatar)?.version !== source.version)
          throw new CharacterConflictError();
        return json(
          store.createSession({
            id,
            title: body?.title,
            seedAvatar: source?.detail.avatar ?? null,
            stash: body?.stash,
            baseline: source
              ? { card: source.detail.card, portraitVersion: source.portraitVersion }
              : null,
            avatar: image ? `${id}.png` : null,
          }),
          { status: 201 },
        );
      } catch (error) {
        if (existsSync(path)) unlinkSync(path);
        if (error instanceof CharacterConflictError)
          return json({ error: error.message, code: error.code }, { status: 409 });
        throw error;
      }
    }
    return null;
  }

  const id = decodeURIComponent(segments[0]!);

  // /api/cocreator/:id/avatar
  if (segments[1] === 'avatar') {
    const path = sessionAvatarPath(id);
    if (!path) return errorResponse('Invalid session id.');

    if (method === 'GET') {
      if (!store.getSession(id)) return notFound('Session not found.');
      // The filename is stable per session, so the client cache-busts the URL with the
      // session's modification time, and the response is revalidated rather than stored.
      const served = await portraitResponse(request, path, 'image/png');
      return served ?? notFound('Session has no avatar.');
    }

    if (method === 'PUT') {
      const form = await request.formData();
      const file = form.get('image');
      if (!(file instanceof File)) return errorResponse('No image provided.');

      const bytes = new Uint8Array(await file.arrayBuffer());
      // The filename is derived from the id, so this is idempotent — but the row still has
      // to learn the avatar exists. The claim is revision-free: the avatar column's only
      // other writer is `replaceSession`, which preserves it, so there is nothing for a
      // revision to arbitrate — and minting one here used to collide with the client's own
      // next revision whenever artwork landed while a debounced save was in flight.
      //
      // Claimed before the bytes land: a rejected or crashed write must not leave artwork on
      // disk that no session names.
      const session = store.setSessionAvatar(id, `${id}.png`);
      if (!session) return notFound('Session not found.');

      await atomicWrite(path, bytes);
      return json(session);
    }

    if (method === 'DELETE') {
      // Released before the file goes, for the same reason the upload claims it first: a
      // rejected or crashed write must not leave the row naming artwork that
      // `GET /:id/avatar` can no longer serve.
      const session = store.setSessionAvatar(id, null);
      if (!session) return notFound('Session not found.');

      if (existsSync(path)) unlinkSync(path);
      return json(session);
    }

    return null;
  }

  // /api/cocreator/:id
  if (segments.length === 1) {
    if (method === 'GET') {
      const session = store.getSession(id);
      return session ? json(session) : notFound('Session not found.');
    }

    // Whole-session write, for the same reason chats have one: granular message endpoints
    // would add a family of client-and-server-disagree bugs to save a few milliseconds.
    if (method === 'PUT') {
      const body = await readJson<ReplaceBody>(request);
      if (!body) return errorResponse('Request body is not valid JSON.');
      if (!Array.isArray(body.messages)) return errorResponse('A messages array is required.');
      if (badRevision(body.revision) || badRevision(body.baseRevision)) {
        return errorResponse('Non-negative revision and baseRevision are required.');
      }
      if (typeof body.saveId !== 'string' || body.saveId.length === 0 || body.saveId.length > 128) {
        return errorResponse('A saveId is required.');
      }

      // A compare-and-swap on `baseRevision`: a tab that loaded an older revision cannot
      // replace this session, however many edits it has made since.
      return saveResponse(
        store.replaceSession(id, {
          revision: body.revision as number,
          baseRevision: body.baseRevision as number,
          saveId: body.saveId,
          title: body.title,
          stash: body.stash,
          examples: body.examples,
          settings: body.settings,
          ...(Object.hasOwn(body, 'compaction') ? { compaction: body.compaction } : {}),
          ...(Object.hasOwn(body, 'finishedAvatar') ? { finishedAvatar: body.finishedAvatar } : {}),
          messages: body.messages,
          ...(Object.hasOwn(body, 'baseline') ? { baseline: body.baseline } : {}),
          ...(Object.hasOwn(body, 'publication') ? { publication: body.publication } : {}),
          ...(Object.hasOwn(body, 'sideChat') ? { sideChat: body.sideChat } : {}),
        }),
      );
    }

    if (method === 'PATCH') {
      const body = await readJson<PatchBody>(request);
      if (!body) return errorResponse('Request body is not valid JSON.');
      if (badRevision(body.revision)) {
        return errorResponse('A non-negative revision is required.');
      }

      return saveResponse(
        store.patchSession(id, {
          revision: body.revision as number,
          title: body.title,
          stash: body.stash,
          examples: body.examples,
          settings: body.settings,
          // Both keys are three-state — absent, null, or a value — so they are only
          // forwarded when the body actually carried them.
          ...(Object.hasOwn(body, 'avatar') ? { avatar: body.avatar } : {}),
          ...(Object.hasOwn(body, 'finishedAvatar') ? { finishedAvatar: body.finishedAvatar } : {}),
        }),
      );
    }

    if (method === 'DELETE') {
      if (!store.deleteSession(id)) return notFound('Session not found.');
      // The working avatar is only reachable through the session, so it goes with it or the
      // directory accumulates orphans nothing can name.
      const path = sessionAvatarPath(id);
      if (path && existsSync(path)) unlinkSync(path);
      return json({ ok: true });
    }
  }

  return null;
}
