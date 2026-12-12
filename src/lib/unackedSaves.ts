/**
 * The saves a queue has sent and not seen acknowledged, per entity, by save id.
 *
 * A stale answer below a save's own revision has two causes that look alike by number: one
 * of this queue's own saves landed and its answer was lost, or another writer — a second
 * tab — saved first. Only the first may be built on unseen, since the server then holds an
 * earlier state of this very document. The save id the answer names (`currentSaveId`) is
 * what tells them apart; a revision number cannot, because every tab counts revisions from
 * the document it loaded, and a tab that made more edits than another saved would
 * otherwise overwrite it.
 *
 * Shared by the chat and Co-Creator save queues: one rule, kept in one place.
 */

import { staleRevisionFrom } from './api.ts';

export class UnackedSaves {
  private readonly sent = new Map<string, Map<string, number>>();

  /** Record a save about to go out: the server may apply it and the answer never come. */
  sending(key: string, saveId: string, revision: number): void {
    const sent = this.sent.get(key) ?? new Map<string, number>();
    this.sent.set(key, sent);
    sent.set(saveId, revision);
  }

  /**
   * The server acknowledged `revision`. It holds that revision or a later one from now on,
   * never an earlier one, so no send at or below it can be what a stale answer names.
   */
  acknowledged(key: string, revision: number): void {
    const sent = this.sent.get(key);
    if (!sent) return;
    for (const [saveId, sentRevision] of sent) {
      if (sentRevision <= revision) sent.delete(saveId);
    }
    if (!sent.size) this.sent.delete(key);
  }

  forget(key: string): void {
    this.sent.delete(key);
  }

  /**
   * The server revision a save of `revision` may be retried on top of, or null when the
   * failure is a real conflict (or not a stale answer at all).
   *
   * Only when the revision the server holds was written by one of this queue's own
   * unacknowledged saves, and is below this save's: the server revision never moves
   * backwards, so at or past our own there is none this save could still claim.
   */
  rebaseOnto(key: string, revision: number, error: unknown): number | null {
    const stale = staleRevisionFrom(error);
    if (!stale || stale.currentRevision >= revision || !stale.currentSaveId) return null;
    return this.sent.get(key)?.get(stale.currentSaveId) === stale.currentRevision
      ? stale.currentRevision
      : null;
  }
}
