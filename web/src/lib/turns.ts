/** Runs `work` when it is its turn. When `signal` stops it before that, it never begins. */
export type InTurn = <T>(work: () => Promise<T>, signal: AbortSignal) => Promise<T>;

/** Lets `most` run at the same time. The others wait, and begin in the order in which they came. */
export function createTurns(most: number): InTurn {
  let running = 0;
  const waiting = new Set<() => void>();

  const turn = (signal: AbortSignal): Promise<void> =>
    new Promise((resolve, reject) => {
      const begin = () => {
        signal.removeEventListener("abort", giveUp);
        waiting.delete(begin);
        running += 1;
        resolve();
      };
      const giveUp = () => {
        waiting.delete(begin);
        reject(signal.reason);
      };
      if (signal.aborted) reject(signal.reason);
      else if (running < most) begin();
      else {
        waiting.add(begin);
        signal.addEventListener("abort", giveUp, { once: true });
      }
    });

  return async (work, signal) => {
    await turn(signal);
    try {
      return await work();
    } finally {
      running -= 1;
      const [next] = waiting;
      next?.();
    }
  };
}
