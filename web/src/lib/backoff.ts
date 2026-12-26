import { elapsed } from "./elapsed";

/**
 * When to try a connection again that the server or the network ended: after a wait that grows, and
 * at once when there is reason to think that it will work now.
 */

const LONGEST_WAIT = 30_000;
/** A connection that held this long was a good one, so the next failure is a first one again. */
const GOOD_CONNECTION = 60_000;

/** 1, 2, 4, 8, 16, 30 s, each times a random 0.5 to 1.5, so that clients do not return as one. */
export function backoff(failures: number): number {
  return Math.min(1000 * 2 ** failures, LONGEST_WAIT) * (0.5 + Math.random());
}

/**
 * Whether a connection that was opened at `openedAt`, or never, has held for long enough. `openedAt`
 * is a moment of `elapsed()`, not of the clock of the day.
 */
export const wasGood = (openedAt: number | null): boolean =>
  openedAt !== null && elapsed() - openedAt >= GOOD_CONNECTION;

/** Calls `wake` when the network is back, and when someone looks at the tab again. */
export function onWake(wake: () => void, signal: AbortSignal): void {
  const onVisibility = () => {
    if (document.visibilityState === "visible") wake();
  };
  window.addEventListener("online", wake, { signal });
  document.addEventListener("visibilitychange", onVisibility, { signal });
}
