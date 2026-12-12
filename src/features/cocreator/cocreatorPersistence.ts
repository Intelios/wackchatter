/**
 * Revision-aware persistence for design sessions.
 *
 * The chat's binding of the same queue, keyed on `sessionId` instead of `chatId`. The
 * mechanism and its guarantees live in `src/lib/revisionQueue.ts`.
 *
 * Every save is the whole session, sent as a compare-and-swap on the revision the server
 * last acknowledged or loaded (`baseRevision`), so a second tab that made more edits can
 * never replace a session the first one saved. A stale answer is retried once — on top of
 * the server's revision — only when the save that wrote that revision is one of this
 * queue's own whose answer was lost (`UnackedSaves`). Anything else is a conflict the
 * caller sees: the server keeps its version and the queue keeps this one.
 */

import type { CocreatorSaveBody, CocreatorSaveSnapshot } from '@shared/types/cocreator.ts';
import type { RevisionSaveQueueEvents } from '../../lib/revisionQueue.ts';
import { RevisionSaveQueue } from '../../lib/revisionQueue.ts';
import { UnackedSaves } from '../../lib/unackedSaves.ts';

export type CocreatorSaveTransport = (
  body: CocreatorSaveBody,
  options?: Pick<RequestInit, 'keepalive'>,
) => Promise<unknown>;
export type CocreatorSaveQueueEvents = RevisionSaveQueueEvents<CocreatorSaveSnapshot>;

export class CocreatorSaveQueue extends RevisionSaveQueue<CocreatorSaveSnapshot> {
  /** The greatest revision the server is known to hold: the one a save replaces. */
  private readonly acked: Map<string, number>;
  private readonly unacked: UnackedSaves;

  constructor(
    save: CocreatorSaveTransport,
    delayMs: number,
    events: CocreatorSaveQueueEvents = {},
  ) {
    const acked = new Map<string, number>();
    const unacked = new UnackedSaves();

    const send = async (
      snapshot: CocreatorSaveSnapshot,
      options?: Pick<RequestInit, 'keepalive'>,
    ): Promise<void> => {
      const sessionId = snapshot.sessionId;
      unacked.sending(sessionId, snapshot.saveId, snapshot.revision);
      try {
        await save({ ...snapshot, baseRevision: acked.get(sessionId) ?? 0 }, options);
      } catch (error) {
        // Our own lost save holds the server: this document already includes it.
        const onto = unacked.rebaseOnto(sessionId, snapshot.revision, error);
        if (onto === null) throw error;
        await save({ ...snapshot, baseRevision: onto }, options);
      }
    };

    super(send, delayMs, (snapshot) => snapshot.sessionId, {
      ...events,
      onSaved: (snapshot) => {
        acked.set(
          snapshot.sessionId,
          Math.max(acked.get(snapshot.sessionId) ?? 0, snapshot.revision),
        );
        unacked.acknowledged(snapshot.sessionId, snapshot.revision);
        events.onSaved?.(snapshot);
      },
    });
    this.acked = acked;
    this.unacked = unacked;
  }

  /** Record the revision received from the server when a session is loaded. */
  override adopt(key: string, revision: number): void {
    this.acked.set(key, Math.max(this.acked.get(key) ?? 0, revision));
    super.adopt(key, revision);
  }

  protected override forget(key: string): void {
    this.unacked.forget(key);
  }
}
