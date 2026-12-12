/**
 * Holds on to the `limit` values most recently asked for, making each on first use.
 *
 * Keys are compared exactly as given, never as anything derived from the value: an image's
 * `src`, for one, reads back absolute while it was asked for relative, so evicting by it
 * would never find the entry.
 */
export function createKeepAlive<T>(limit: number, make: (key: string) => T) {
  const held = new Map<string, T>();
  return {
    /** The value for `key`, made if new; either way it becomes the most recent. */
    get(key: string): T {
      if (held.has(key)) {
        const known = held.get(key) as T;
        held.delete(key);
        held.set(key, known);
        return known;
      }
      const value = make(key);
      held.set(key, value);
      while (held.size > limit) {
        const stalest = held.keys().next().value;
        if (stalest === undefined) break;
        held.delete(stalest);
      }
      return value;
    },
    /** What is held, stalest first. */
    keys(): string[] {
      return [...held.keys()];
    },
  };
}
