type Eraser = () => unknown;

const erasers = new Set<Eraser>();

/**
 * Registers what must go when the person at this browser changes: an open socket, a store of
 * drafts, a worker that holds titles. An eraser runs once. Call the result to take it back.
 *
 * Only what lives in memory needs this. What is saved with `writeStored`, or with `idb-keyval` in
 * its default store, is erased anyway, also by a page that never loaded the code that saved it.
 */
export function onErase(eraser: Eraser): () => void {
  erasers.add(eraser);
  return () => {
    erasers.delete(eraser);
  };
}

/** Runs every eraser, even if one fails, and then throws the first failure. */
export async function runErasers(): Promise<void> {
  const all = [...erasers];
  erasers.clear();
  const results = await Promise.allSettled(all.map((eraser) => Promise.resolve().then(eraser)));
  for (const result of results) if (result.status === "rejected") throw result.reason;
}
