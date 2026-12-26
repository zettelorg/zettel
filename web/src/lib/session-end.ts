/**
 * How the end of a session is told upwards, and what has to happen before anybody is asked to sign in
 * again. Whatever holds something of the person that is not saved shows it first: after the question,
 * the next one to sign in may be somebody else.
 */

type Hold = () => Promise<void> | null;

const listeners = new Set<() => void>();
const holds = new Set<Hold>();

/** Calls `listener` when something below the app hears from the server that the session is over. */
export function onSessionEnd(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The server has said that the session is over. */
export function sessionHasEnded(): void {
  for (const listener of [...listeners]) listener();
}

/**
 * Registers something to be done before the question to sign in. `hold` answers `null` when it has
 * nothing to show, or a promise that settles when the person has seen it. Call the result to take
 * it back.
 */
export function holdSignIn(hold: Hold): () => void {
  holds.add(hold);
  return () => {
    holds.delete(hold);
  };
}

/** What the question to sign in has to wait for, or `null` when it can be asked at once. */
export function signInHeld(): Promise<void> | null {
  const waits = [...holds].flatMap((hold) => hold() ?? []);
  if (waits.length === 0) return null;
  return Promise.allSettled(waits).then(() => undefined);
}
