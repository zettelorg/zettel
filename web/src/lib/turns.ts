/** Runs `work` when it is its turn. When `signal` stops it before that, it never begins. */
export type InTurn = <T>(work: () => Promise<T>, signal: AbortSignal) => Promise<T>;

/**
 * Lets `most` run at the same time, the first of them at once. The others wait, and begin in the order in
 * which they came.
 */
export function createTurns(most: number): InTurn {
  let running = 0;
  const waiting = new Set<() => void>();

  /** Lets the first one look whether there is a place. There is no harm in calling it too often. */
  const wake = () => {
    const [next] = waiting;
    next?.();
  };

  const isWoken = (signal: AbortSignal): Promise<void> =>
    new Promise((resolve) => {
      const go = () => {
        waiting.delete(go);
        signal.removeEventListener("abort", go);
        resolve();
      };
      waiting.add(go);
      signal.addEventListener("abort", go, { once: true });
    });

  return async (work, signal) => {
    try {
      signal.throwIfAborted();
      while (running >= most) {
        await isWoken(signal);
        signal.throwIfAborted();
      }
    } catch (error) {
      // It may have been woken for a place that it does not take.
      wake();
      throw error;
    }
    running += 1;
    try {
      return await work();
    } finally {
      running -= 1;
      wake();
    }
  };
}
