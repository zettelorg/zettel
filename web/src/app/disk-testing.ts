/**
 * The browser's database for a test, as `idb-keyval` keeps it in its default store. A test file
 * puts it in place with `vi.mock("idb-keyval", async () => (await import("./disk-testing")).keyval)`.
 * Nothing here may import what uses the database: it is loaded in its place.
 */

/** While `busy` is set, a write waits for it, as one does behind another tab's. */
export const disk: {
  store: Map<string, unknown>;
  broken: boolean;
  busy: Promise<void> | null;
  written: string[];
} = { store: new Map(), broken: false, busy: null, written: [] };

const unless = <Value>(value: () => Value) =>
  disk.broken
    ? Promise.reject(new DOMException("no", "InvalidStateError"))
    : Promise.resolve(value());

export const keyval = {
  get: (key: string) => unless(() => structuredClone(disk.store.get(key))),
  getMany: (wanted: string[]) =>
    unless(() => wanted.map((key) => structuredClone(disk.store.get(key)))),
  set: async (key: string, value: unknown) => {
    const copy = structuredClone(value);
    await disk.busy;
    return unless(() => {
      disk.written.push(key);
      disk.store.set(key, copy);
    });
  },
  del: (key: string) => unless(() => void disk.store.delete(key)),
  delMany: (gone: string[]) => unless(() => gone.forEach((key) => disk.store.delete(key))),
  clear: () => unless(() => disk.store.clear()),
  keys: () => unless(() => [...disk.store.keys()]),
};
