/** Runs `work` when it is its turn. When `signal` stops it before that, it never begins. */
export type InTurn = <T>(work: () => Promise<T>, signal: AbortSignal) => Promise<T>;

/**
 * Lets `most` run at the same time, the first of them at once. The others wait, and begin in the order in
 * which they came.
 */
export function createTurns(most: number): InTurn {
  let running = 0;
  const waiting = new Set<() => void>();

  const run = async <T>(work: () => Promise<T>): Promise<T> => {
    running += 1;
    try {
      return await work();
    } finally {
      running -= 1;
      const [next] = waiting;
      next?.();
    }
  };

  return (work, signal) => {
    if (signal.aborted) return Promise.reject(signal.reason);
    if (running < most) return run(work);
    return new Promise((resolve, reject) => {
      const begin = () => {
        waiting.delete(begin);
        signal.removeEventListener("abort", giveUp);
        run(work).then(resolve, reject);
      };
      const giveUp = () => {
        waiting.delete(begin);
        reject(signal.reason);
      };
      waiting.add(begin);
      signal.addEventListener("abort", giveUp, { once: true });
    });
  };
}
